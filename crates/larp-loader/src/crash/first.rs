//! The first words of a crash report, written with nothing that can fail again: no memory asked for, no lock
//! waited for, a file opened at the start. (So an address stands there bare, but in our own program: a module's name is
//! asked of Windows' loader, whose lock another thread may hold for good. It is put in once the words are written.)
//! And the guard against a report inside a report.
//!
//! A report asks for memory. Where the fault came of a damaged heap, that faulted too, its handler began a
//! report of the new fault, and so on until the stack was gone: the crash log then named the handler
//! (1.0.14, one player), and the first fault was lost.
//!
//! So a report begins with a line made on the stack: of an exception that nobody handles as a whole short
//! record in the crash log ([`record`]), which the full one then takes the place of ([`to_replace`]); of one that may
//! still be handled in the play log only ([`say`]). A second fault of the same thread under its own report gets none of its
//! own; if nobody handles it, the first one's record is made by the thread kept for that, whose part of the heap is
//! another, and the process ends ([`give_up`]).
//!
//! Windows' own search for a handler can fault as well, where the stack it goes up by is damaged: that fault is
//! searched for in the same way, faults at the same place, and so on until the stack is gone (1.0.14, one player: a
//! call of address 0 in a driver). The same fault inside its own search, [`SAME`] times, ends the process with the first
//! one's record ([`searching`]).

use super::*;
use std::fmt::Write as _;
use std::os::windows::fs::FileExt;
use std::sync::OnceLock;
use std::sync::atomic::AtomicU32;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, TerminateProcess};

pub(super) fn this_thread() -> u32 {
    // SAFETY: a plain query.
    unsafe { GetCurrentThreadId() }
}

/// Text on the stack; what does not fit is left out. (Whoever has one is not inlined: the handler's own frame stays
/// small for a thread whose stack is at its end.)
struct Line {
    text: [u8; 1024],
    len: usize,
}

impl Line {
    fn new() -> Line {
        Line { text: [0; 1024], len: 0 }
    }
    fn bytes(&self) -> &[u8] {
        &self.text[..self.len]
    }
}

impl std::fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let n = s.len().min(self.text.len() - self.len);
        self.text[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

/// `s`, its first 300 bytes at most: room is kept for what matters more.
fn cut(s: &str) -> &str {
    &s[..s.floor_char_boundary(300)]
}

/// Our own program, looked up at the start: where it lies, how large it is, its name.
static OURS: OnceLock<(usize, usize, String)> = OnceLock::new();
/// Where Windows' ntdll lies, whose code searches for an exception's handler, and how large it is.
static NTDLL: OnceLock<(usize, usize)> = OnceLock::new();

/// Where the module `name` lies (null: this program) and how large it is.
fn image(name: *const u16) -> Option<(usize, usize)> {
    // SAFETY: a terminated name or null, and an image that stays mapped: the headers of it.
    unsafe {
        let base = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(name) as usize;
        if base == 0 {
            return None;
        }
        let headers = base + ((base + 0x3C) as *const u32).read_unaligned() as usize;
        // (`SizeOfImage`.)
        Some((base, ((headers + 0x50) as *const u32).read_unaligned() as usize))
    }
}

fn note_ours() {
    if let Some(ntdll) = image(windows_sys::w!("ntdll.dll")) {
        let _ = NTDLL.set(ntdll);
    }
    let Some((base, size)) = image(null_mut()) else { return };
    let name = std::env::current_exe().ok().and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned()));
    let _ = OURS.set((base, size, name.unwrap_or_else(|| "larp.exe".into())));
}

/// The place in our own program, else the bare address: whether it is ours.
fn place(to: &mut Line, address: usize) -> bool {
    if let Some((base, size, name)) = OURS.get()
        && (*base..base + size).contains(&address)
    {
        let _ = write!(to, "{}+{:#x}", cut(name), address - base);
        return true;
    }
    let _ = write!(to, "{address:#x}");
    false
}

/// The module `address` is in and the place there, else the address. Asks Windows' loader, so may wait for ever.
fn named_place(to: &mut Line, address: usize) {
    use windows_sys::Win32::System::Diagnostics::Debug::RtlPcToFileHeader;
    #[cfg(test)]
    if super::tests_heap::NO_NAMES.load(Ordering::SeqCst) {
        loop {
            std::thread::park();
        }
    }
    let mut base = null_mut();
    // SAFETY: looks the address up among the loaded images.
    unsafe { RtlPcToFileHeader(address as *const _, &mut base) };
    let mut path = [0u16; 260];
    // SAFETY: a loaded image, and the buffer's length.
    let len = if base.is_null() { 0 } else { unsafe { GetModuleFileNameW(base as HMODULE, path.as_mut_ptr(), path.len() as u32) } };
    if len == 0 {
        let _ = write!(to, "{address:#x}");
        return;
    }
    let path = &path[..len as usize];
    let name = path.iter().rposition(|&c| c == u16::from(b'\\')).map_or(path, |at| &path[at + 1..]);
    for &c in name {
        let _ = to.write_char(u8::try_from(c).ok().filter(|c| (b' '..=b'~').contains(c)).map_or('?', char::from));
    }
    let _ = write!(to, "+{:#x}", address - base as usize);
}

/// `0xc0000005 at larp.exe+0x1234 (read 0x18: thread 77)`. `named`: with the name of another module than ours
/// ([`named_place`]), else its bare address. Whether there was nothing to look up.
///
/// # Safety
/// `info` is of an exception being dispatched.
unsafe fn fault(to: &mut Line, info: *const EXCEPTION_POINTERS, thread: u32, named: bool) -> bool {
    // SAFETY: the caller's.
    let record = unsafe { &*(*info).ExceptionRecord };
    let _ = write!(to, "{:#010x} at ", record.ExceptionCode as u32);
    let address = record.ExceptionAddress as usize;
    let ours = if named {
        named_place(to, address);
        true
    } else {
        place(to, address)
    };
    if record.ExceptionCode == EXCEPTION_ACCESS_VIOLATION {
        let kind = match record.ExceptionInformation[0] {
            0 => "read",
            1 => "write",
            _ => "execute",
        };
        let _ = writeln!(to, " ({kind} {:#x}: thread {thread})", record.ExceptionInformation[1]);
    } else {
        let _ = writeln!(to, " (thread {thread})");
    }
    ours
}

/// Written to the play log as it is, past the queue of lines and the lock of the error output.
fn print(text: &[u8]) {
    use windows_sys::Win32::Storage::FileSystem::WriteFile;
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE};
    let mut n = 0;
    // SAFETY: the bytes and their length; a handle that is none is refused.
    unsafe { WriteFile(GetStdHandle(STD_ERROR_HANDLE), text.as_ptr(), text.len() as u32, &mut n, null_mut()) };
}

/// The first line of a fault that somebody may still handle: in the play log.
///
/// # Safety
/// As [`fault`].
#[cold]
#[inline(never)]
pub(super) unsafe fn say(info: *const EXCEPTION_POINTERS, thread: u32) {
    let mut line = Line::new();
    let _ = line.write_str("larp: fault ");
    // SAFETY: the caller's.
    unsafe { fault(&mut line, info, thread, false) };
    print(line.bytes());
}

/// The same of a fault of the report itself.
///
/// # Safety
/// As [`fault`].
#[cold]
#[inline(never)]
pub(super) unsafe fn say_second(info: *const EXCEPTION_POINTERS) {
    let mut line = Line::new();
    // SAFETY: the caller's.
    unsafe { second(&mut line, "the report of it", info) };
    print(line.bytes());
}

unsafe fn second(to: &mut Line, what: &str, info: *const EXCEPTION_POINTERS) {
    let _ = write!(to, "  {what} failed itself: ");
    // SAFETY: the caller's.
    unsafe { fault(to, info, this_thread(), false) };
}

/// The crash log, open from the start.
static OPEN: OnceLock<std::fs::File> = OnceLock::new();

pub(super) fn keep_open(file: &std::path::Path) {
    note_ours();
    if let Ok(f) = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(file) {
        let _ = OPEN.set(f);
    }
}

/// The short record at the crash log's end: where it begins and ends, and whose it is (0: none).
static SHORT: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static SHORT_OF: AtomicU32 = AtomicU32::new(0);

/// Whether a thread of ours writes to the crash log. Waited for a moment only, since that thread may be the
/// one that failed; without it a record goes behind the others.
static WRITING: AtomicU32 = AtomicU32::new(0);

pub(super) struct FileLock(bool);

impl FileLock {
    pub(super) fn take() -> FileLock {
        for n in 0..200 {
            if WRITING.compare_exchange(0, this_thread(), Ordering::AcqRel, Ordering::Relaxed).is_ok() {
                return FileLock(true);
            }
            if n > 0 {
                // SAFETY: a plain wait.
                unsafe { windows_sys::Win32::System::Threading::Sleep(1) };
            }
        }
        FileLock(false)
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        if self.0 {
            WRITING.store(0, Ordering::Release);
        }
    }
}

/// Behind what the crash log holds: where that is.
fn append(text: &[u8]) -> Option<[usize; 2]> {
    let f = OPEN.get()?;
    let at = f.metadata().ok()?.len();
    f.seek_write(text, at).ok().filter(|&n| n == text.len())?;
    Some([at as usize, at as usize + text.len()])
}

/// The short record of a fault nobody handles, of `thread`: the two lines the launcher reads. Once.
///
/// # Safety
/// As [`fault`].
#[cold]
#[inline(never)]
pub(super) unsafe fn record(info: *const EXCEPTION_POINTERS, thread: u32) {
    if SHORT_OF.load(Ordering::Acquire) == thread {
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut line = Line::new();
    let words = |line: &mut Line, with_name: bool| {
        let named = NAMED.get().map_or("", |s| cut(s));
        let card = CARD.get().map_or(", no card opened yet", |s| cut(s));
        line.len = 0;
        // SAFETY: a plain query.
        let _ = write!(line, "unix time {now}, process {}{named}{card}\nlarp: unhandled exception ", unsafe { GetCurrentProcessId() });
        // SAFETY: the caller's.
        unsafe { fault(line, info, thread, with_name) }
    };
    let whole = words(&mut line, false);
    {
        let _lock = FileLock::take();
        let Some(ends) = append(line.bytes()) else {
            print(line.bytes());
            return;
        };
        for (to, at) in SHORT.iter().zip(ends) {
            to.store(at, Ordering::Relaxed);
        }
        SHORT_OF.store(thread, Ordering::Release);
    }
    if !whole {
        words(&mut line, true);
        reword(line.bytes(), thread);
    }
}

/// Puts `text` in the place of the short record of `thread`, if that is the crash log's end still.
fn reword(text: &[u8], thread: u32) {
    let lock = FileLock::take();
    let Some(f) = OPEN.get().filter(|_| lock.0 && SHORT_OF.load(Ordering::Acquire) == thread) else { return };
    let [begin, end] = SHORT.each_ref().map(|v| v.load(Ordering::Relaxed) as u64);
    if f.metadata().is_ok_and(|m| m.len() == end) && f.seek_write(text, begin).is_ok_and(|n| n == text.len()) {
        // (It may be the shorter one.)
        let end = begin + text.len() as u64;
        let _ = f.set_len(end);
        SHORT[1].store(end as usize, Ordering::Relaxed);
    }
}

/// `file` open where the short record begins, if what is to be written is the full one of the same fault and
/// nothing came behind it. (Longer than the short one, so nothing of that is left.) With [`FileLock`] held.
pub(super) fn to_replace(file: &std::path::Path) -> Option<std::fs::File> {
    use std::io::{Seek, SeekFrom};
    let of = SHORT_OF.load(Ordering::Acquire);
    if of == 0 || WRITING.load(Ordering::Acquire) != this_thread() || !slot().is_some_and(|s| s.failed.load(Ordering::Relaxed) == of) {
        return None;
    }
    SHORT_OF.store(0, Ordering::Release);
    let [begin, end] = SHORT.each_ref().map(|v| v.load(Ordering::Relaxed) as u64);
    let mut f = std::fs::OpenOptions::new().write(true).open(file).ok()?;
    (f.metadata().ok()?.len() == end && f.seek(SeekFrom::Start(begin)).is_ok()).then_some(f)
}

/// The record written ahead of a report's end: where it begins and ends (0: none). Read and set with [`FileLock`].
static AHEAD: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];

pub(super) fn ahead_is([begin, end]: [u64; 2]) {
    AHEAD[0].store(begin as usize, Ordering::Relaxed);
    AHEAD[1].store(end as usize, Ordering::Relaxed);
}

/// `file` open where the record written ahead begins, if it is the file's end still. It is none after this.
pub(super) fn ahead(file: &std::path::Path) -> Option<std::fs::File> {
    use std::io::{Seek, SeekFrom};
    let [begin, end] = AHEAD.each_ref().map(|v| v.swap(0, Ordering::Relaxed) as u64);
    if end == 0 || WRITING.load(Ordering::Acquire) != this_thread() {
        return None;
    }
    let mut f = std::fs::OpenOptions::new().write(true).open(file).ok()?;
    (f.metadata().ok()?.len() == end && f.seek(SeekFrom::Start(begin)).is_ok()).then_some(f)
}

/// The same, or the file's end where there is none, and where that is.
pub(super) fn ahead_or_end(file: &std::path::Path) -> Option<(std::fs::File, u64)> {
    use std::io::{Seek, SeekFrom};
    let mut f = match ahead(file) {
        Some(f) => f,
        None => {
            let mut f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(file).ok()?;
            f.seek(SeekFrom::End(0)).ok()?;
            f
        }
    };
    let begin = f.stream_position().ok()?;
    Some((f, begin))
}

/// A report under way on a thread.
pub(super) struct UnderWay {
    thread: AtomicU32,
    /// A place in the stack of the report: what runs under it is deeper.
    stack: AtomicUsize,
    info: AtomicUsize,
    /// What `info` led to as the report began ([`Fault`]).
    fault: [AtomicUsize; 5],
    /// The thread that failed: this one, or the one that waits for this one's report.
    failed: AtomicU32,
    /// It is given up already.
    over: AtomicBool,
}

static REPORTS: [UnderWay; 32] = [const {
    UnderWay {
        thread: AtomicU32::new(0),
        stack: AtomicUsize::new(0),
        info: AtomicUsize::new(0),
        fault: [const { AtomicUsize::new(0) }; 5],
        failed: AtomicU32::new(0),
        over: AtomicBool::new(false),
    }
}; 32];

/// Where an exception's record and registers lie, then its code, place and the address it was about.
type Fault = [usize; 5];

/// # Safety
/// `info` is of an exception being dispatched.
unsafe fn fault_of(info: *const EXCEPTION_POINTERS) -> Fault {
    // SAFETY: the caller's.
    let (at, record) = unsafe { (&*info, &*(*info).ExceptionRecord) };
    let about = if record.ExceptionCode == EXCEPTION_ACCESS_VIOLATION { record.ExceptionInformation[1] } else { 0 };
    [at.ExceptionRecord as usize, at.ContextRecord as usize, record.ExceptionCode as u32 as usize, record.ExceptionAddress as usize, about]
}

impl UnderWay {
    /// Whether the fault it reports lies where it did: the stack it is in was not used again since.
    fn holds(&self) -> bool {
        let was = self.fault.each_ref().map(|v| v.load(Ordering::Relaxed));
        let info = self.info.load(Ordering::Relaxed) as *const EXCEPTION_POINTERS;
        // SAFETY: further out in a stack than the report, so there still. The record is read only where the first
        // address of it stands yet.
        unsafe { [(*info).ExceptionRecord as usize, (*info).ContextRecord as usize] == was[..2] && fault_of(info) == was }
    }

    /// Its report ended without its end.
    fn let_go(&self) {
        // (What it wrote stays, and is not taken for the next fault's.)
        let _ = SHORT_OF.compare_exchange(self.failed.load(Ordering::Relaxed), 0, Ordering::AcqRel, Ordering::Relaxed);
        self.thread.store(0, Ordering::Release);
    }
}

fn slot() -> Option<&'static UnderWay> {
    let thread = this_thread();
    REPORTS.iter().find(|r| r.thread.load(Ordering::Acquire) == thread)
}

/// This thread's report, if this runs under it. (One that was left without its end, by an exception that was
/// taken further out, is let go: this runs further out than it, or its fault is there no more.)
pub(super) fn under_way() -> Option<&'static UnderWay> {
    let slot = slot()?;
    let (mut low, mut high) = (0, 0);
    // SAFETY: this thread's stack bounds.
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    let here = std::ptr::from_ref(&low) as usize;
    let there = slot.stack.load(Ordering::Relaxed);
    if here < there && there < high && slot.holds() {
        return Some(slot);
    }
    slot.let_go();
    None
}

pub(super) struct Entered(Option<&'static UnderWay>);

/// This thread reports `info`, of the thread `failed`, until this is dropped. `stack`: a place in the frame of the
/// report.
pub(super) fn enter(info: *const EXCEPTION_POINTERS, failed: u32, stack: usize) -> Entered {
    if under_way().is_some() {
        return Entered(None);
    }
    let thread = this_thread();
    let slot = REPORTS.iter().find(|r| r.thread.compare_exchange(0, thread, Ordering::AcqRel, Ordering::Relaxed).is_ok());
    if let Some(slot) = slot {
        slot.stack.store(stack, Ordering::Relaxed);
        slot.info.store(info as usize, Ordering::Relaxed);
        // SAFETY: the exception that is reported.
        for (to, value) in slot.fault.iter().zip(unsafe { fault_of(info) }) {
            to.store(value, Ordering::Relaxed);
        }
        slot.failed.store(failed, Ordering::Relaxed);
        slot.over.store(false, Ordering::Relaxed);
    }
    Entered(slot)
}

impl Drop for Entered {
    fn drop(&mut self) {
        if let Some(slot) = self.0 {
            slot.thread.store(0, Ordering::Release);
        }
    }
}

/// The process ends with the first fault, `of`, after `info`, one of its own report that nobody handles. The
/// first is in the crash log before anything else is tried.
///
/// # Safety
/// As [`fault`]; `of` is of this thread.
#[cold]
#[inline(never)]
pub(super) unsafe fn give_up(of: &UnderWay, info: *const EXCEPTION_POINTERS) -> ! {
    let first = of.info.load(Ordering::Relaxed) as *const EXCEPTION_POINTERS;
    let code = of.fault[2].load(Ordering::Relaxed) as u32;
    let begun = of.over.swap(true, Ordering::Relaxed);
    // SAFETY: the first exception's thread is under its report still: here, or waiting for this one.
    unsafe { end(first, of.failed.load(Ordering::Relaxed), code, begun, "the report of it", info) }
}

/// The process ends with the fault `first` of the thread `failed` and its `code`, after `info`, one of `what`.
/// `begun`: that is on its way already.
///
/// # Safety
/// As [`fault`], of both.
#[cold]
#[inline(never)]
unsafe fn end(first: *const EXCEPTION_POINTERS, failed: u32, code: u32, begun: bool, what: &str, info: *const EXCEPTION_POINTERS) -> ! {
    if !begun {
        // SAFETY: the caller's.
        unsafe {
            record(first, failed);
            // (Nothing where this is the thread kept for it.)
            hand_over(first);
        }
        let mut line = Line::new();
        // SAFETY: the caller's.
        unsafe { second(&mut line, what, info) };
        {
            let _lock = FileLock::take();
            append(line.bytes());
        }
        print(line.bytes());
        print(larp_core::runlog::record_noted().as_bytes());
    }
    loop {
        // SAFETY: the process's own end, with the code it would have ended with.
        unsafe { TerminateProcess(GetCurrentProcess(), code) };
    }
}

/// So many times the same fault inside its own search for a handler: it does not end by itself. (Each takes some 4 KB of
/// the stack.)
const SAME: usize = 8;

/// A thread's faults that lie in one another's search for a handler: the first of them and the last, and how often the
/// last came the same way.
struct Search {
    thread: AtomicU32,
    first: [AtomicUsize; 5],
    last: [AtomicUsize; 5],
    same: AtomicUsize,
    /// [`within`] is at work there.
    looks: AtomicBool,
}

/// By the thread's number: of two threads with one place the later has it.
static SEARCHES: [Search; 64] = [const {
    Search {
        thread: AtomicU32::new(0),
        first: [const { AtomicUsize::new(0) }; 5],
        last: [const { AtomicUsize::new(0) }; 5],
        same: AtomicUsize::new(0),
        looks: AtomicBool::new(false),
    }
}; 64];

/// Whether `context`, of this thread, was met while the exception whose registers lie at `out` is given to its handlers:
/// Windows begins that with the stack right at them, and the way up from here comes through there. (The record of one
/// that was handled long ago can stand further out just as well.)
///
/// # Safety
/// `context` is of an exception being dispatched on this thread, whose stack is `low..high`.
#[inline(never)]
unsafe fn within(context: *const CONTEXT, out: usize, low: usize, high: usize) -> bool {
    // SAFETY: the caller's.
    let mut at = Aligned16(unsafe { *context });
    (0..128).any(|_| at.0.Rsp as usize == out || (at.0.Rsp as usize) > out || !step(&mut at.0, low, high)) && at.0.Rsp as usize == out
}

/// Notes the fault `info` of this thread, before it is reported or a handler is searched for. Whether it is the last one
/// again, met by Windows' search for that one's handler: nothing new to say of it. The [`SAME`]th time does not return.
///
/// # Safety
/// As [`fault`].
#[inline(never)]
pub(super) unsafe fn searching(info: *const EXCEPTION_POINTERS) -> bool {
    let thread = this_thread();
    let search = &SEARCHES[thread as usize / 4 % SEARCHES.len()];
    // SAFETY: the caller's.
    let now = unsafe { fault_of(info) };
    let set = |to: &[AtomicUsize; 5]| to.iter().zip(now).for_each(|(to, value)| to.store(value, Ordering::Relaxed));
    let (mut low, mut high) = (0, 0);
    // SAFETY: this thread's stack bounds.
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    // Whether `was` is being searched for still: its record stands further out in this stack, as it was.
    let holds = |was: Fault| {
        let [record, context, ..] = was;
        let pointers = EXCEPTION_POINTERS { ExceptionRecord: record as *mut _, ContextRecord: context as *mut _ };
        // (An exception may come on a stack that is not the thread's own.)
        low <= now[0]
            && now[0] < record
            && record.is_multiple_of(8)
            && record + size_of::<windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_RECORD>() <= high
            && (now[0]..high).contains(&context)
            // SAFETY: inside the used part of this thread's stack; only plain numbers are read.
            && unsafe { fault_of(&pointers) } == was
    };
    let was = search.last.each_ref().map(|v| v.load(Ordering::Relaxed));
    let inside = search.thread.load(Ordering::Acquire) == thread && holds(was) && {
        // (Where the look itself faults it is not taken again.)
        // SAFETY: the exception's registers.
        search.looks.swap(true, Ordering::Relaxed) || {
            let inside = unsafe { within((*info).ContextRecord, was[1], low, high) };
            search.looks.store(false, Ordering::Relaxed);
            inside
        }
    };
    if !inside {
        search.thread.store(0, Ordering::Release);
        set(&search.first);
        set(&search.last);
        search.same.store(0, Ordering::Relaxed);
        search.looks.store(false, Ordering::Relaxed);
        search.thread.store(thread, Ordering::Release);
        return false;
    }
    set(&search.last);
    let windows = NTDLL.get().is_some_and(|(base, size)| (*base..base + size).contains(&now[3]));
    if !windows || now[2..] != was[2..] {
        search.same.store(0, Ordering::Relaxed);
        return false;
    }
    if search.same.fetch_add(1, Ordering::Relaxed) + 1 >= SAME {
        let first = search.first.each_ref().map(|v| v.load(Ordering::Relaxed));
        // (Where the first is there no more, this one it is.)
        let of = if holds(first) { first } else { now };
        let pointers = EXCEPTION_POINTERS { ExceptionRecord: of[0] as *mut _, ContextRecord: of[1] as *mut _ };
        // SAFETY: an exception of this thread's that is being dispatched further out.
        unsafe { end(&pointers, thread, of[2] as u32, false, "the search for its handler", info) };
    }
    true
}
