//! What a cache of short decoded Opus clips would save
//! (`LARP_OPUS_REUSE_STATS=1`). It only watches: every packet is decoded as
//! without it and no decoded sound is kept.
//!
//! The cache it plays through (short clips, a few probes, replay on a miss:
//! the form of PengVIn's short-clip cache) is this: each decoding thread keeps whole clips of at
//! most four (and, beside it, eight) packets, from a stream's activation or
//! decoder reset to the next reset or deactivation. A stream that starts with
//! the packets of a kept clip would take its sound from there. If it then goes
//! another way, the decoder has to catch up: every packet skipped is decoded
//! after all, and is charged here at what it took. So are the lookups, the
//! copy of a kept clip's sound out and keeping a new clip.
//!
//! All times are elapsed time of one thread, not processor samples: a thread
//! set aside in the middle counts its wait.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Packets a kept clip may have, the two caches played side by side.
const LIMITS: [usize; 2] = [4, 8];
/// Bytes of one cache over all its threads.
const BUDGET: usize = 8 << 20;
/// The largest packet and the longest decoded packet a clip may hold.
const PACKET_BYTES: usize = 1276;
const PACKET_FRAMES: usize = 960;
/// Replay costs kept for the percentiles, the newest.
const SAMPLES: usize = 4096;
const EVERY: Duration = Duration::from_secs(10);

/// Commands the model leaves out, by why.
#[derive(Clone, Copy)]
pub(super) enum Aside {
    /// Converted sound with nothing to decode.
    ConvertOnly,
    /// Decoded and converted.
    Converted,
    /// Run in the title's own call, on no decoding thread.
    TitleCall,
    Refused,
}

static ASIDE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| larp_core::switch::on("LARP_OPUS_REUSE_STATS"))
}

pub(super) fn aside(why: Aside) {
    ASIDE[why as usize].fetch_add(1, Ordering::Relaxed);
}

/// A stream's packets since its activation or reset, and what each cache
/// would have done with them.
#[derive(Default)]
pub(super) struct Sequence {
    /// The channel count, then each packet after its length: of the first
    /// packets only, as many as the longest clip has.
    key: Vec<u8>,
    packets: usize,
    /// Bytes of packets and of decoded sound, of those in `key`.
    bytes: usize,
    /// A packet no clip may hold, or one refused: nothing of this is kept or
    /// served.
    unfit: bool,
    state: [Playing; LIMITS.len()],
}

/// One cache's view of a sequence.
#[derive(Default, Clone, Copy)]
struct Playing {
    /// No longer served: the decoder runs as without a cache.
    live: bool,
    /// Packets served and not decoded yet by the model, and what decoding
    /// them took.
    deferred: u32,
    deferred_ns: u64,
}

struct Clip {
    key: Vec<u8>,
    /// Where each of the clip's prefixes ends in `key`.
    ends: Vec<usize>,
    bytes: usize,
}

#[derive(Default, Debug, Clone, PartialEq)]
struct Totals {
    served: u64,
    /// Sequences that ended with everything served still undecoded.
    clean: u64,
    diverged: u64,
    /// Divergences by the packets served before them, 1 to 8.
    diverged_after: [u64; 8],
    replayed: u64,
    /// Sequences too long to keep.
    long: u64,
    kept: u64,
    evicted: u64,
    avoided_ns: u64,
    replay_ns: u64,
    lookup_ns: u64,
    copy_ns: u64,
    keep_ns: u64,
    replay_worst_ns: u64,
    replay_worst_packets: u32,
}

impl Totals {
    fn net_ns(&self) -> i64 {
        self.avoided_ns as i64 - (self.replay_ns + self.lookup_ns + self.copy_ns + self.keep_ns) as i64
    }
}

/// One thread's cache of one clip length.
struct Cache {
    limit: usize,
    budget: usize,
    /// Every prefix of every kept clip, with how many clips have it.
    prefixes: HashMap<Vec<u8>, u32>,
    whole: HashSet<Vec<u8>>,
    /// Oldest first.
    clips: VecDeque<Clip>,
    bytes: usize,
    totals: Totals,
    /// Nanoseconds of the newest replays.
    replays: VecDeque<u64>,
}

impl Cache {
    fn new(limit: usize, budget: usize) -> Cache {
        Cache {
            limit,
            budget,
            prefixes: HashMap::new(),
            whole: HashSet::new(),
            clips: VecDeque::new(),
            bytes: 0,
            totals: Totals::default(),
            replays: VecDeque::new(),
        }
    }

    /// The sequence's next packet, already added to `seq`, took `ns` to
    /// decode to `pcm`.
    fn packet(&mut self, seq: &mut Sequence, which: usize, ns: u64, pcm: &[f32], out: &mut Vec<f32>) {
        let recordable = !seq.unfit && seq.packets <= self.limit;
        let mut hit = false;
        if !seq.state[which].live {
            let started = Instant::now();
            hit = recordable && self.prefixes.contains_key(&seq.key);
            self.totals.lookup_ns += started.elapsed().as_nanos() as u64;
            if !hit {
                self.diverge(&mut seq.state[which]);
            }
        }
        if !hit {
            // A packet of a clip that may be kept has its sound recorded.
            if recordable {
                let started = Instant::now();
                out.clear();
                out.extend_from_slice(pcm);
                std::hint::black_box(&out);
                self.totals.keep_ns += started.elapsed().as_nanos() as u64;
            }
            return;
        }
        let started = Instant::now();
        out.clear();
        out.extend_from_slice(pcm);
        std::hint::black_box(&out);
        self.totals.copy_ns += started.elapsed().as_nanos() as u64;
        let state = &mut seq.state[which];
        state.deferred += 1;
        state.deferred_ns += ns;
        self.totals.served += 1;
        self.totals.avoided_ns += ns;
    }

    /// The stream goes another way: what was served is decoded after all.
    fn diverge(&mut self, state: &mut Playing) {
        state.live = true;
        let (packets, ns) = (std::mem::take(&mut state.deferred), std::mem::take(&mut state.deferred_ns));
        if packets == 0 {
            return;
        }
        let t = &mut self.totals;
        t.diverged += 1;
        t.diverged_after[(packets as usize - 1).min(7)] += 1;
        t.replayed += u64::from(packets);
        t.replay_ns += ns;
        t.replay_worst_ns = t.replay_worst_ns.max(ns);
        t.replay_worst_packets = t.replay_worst_packets.max(packets);
        if self.replays.len() == SAMPLES {
            self.replays.pop_front();
        }
        self.replays.push_back(ns);
    }

    /// The sequence ended by a reset or deactivation: it is whole.
    fn end(&mut self, seq: &Sequence, which: usize) {
        let state = seq.state[which];
        self.totals.clean += u64::from(!state.live && state.deferred > 0);
        if seq.unfit || seq.packets == 0 {
            return;
        }
        if seq.packets > self.limit {
            self.totals.long += 1;
            return;
        }
        let started = Instant::now();
        if !self.whole.contains(&seq.key) && seq.bytes <= self.budget {
            while self.bytes + seq.bytes > self.budget {
                self.evict();
            }
            let mut ends = Vec::with_capacity(seq.packets);
            let mut at = 1;
            while at + 2 <= seq.key.len() {
                at += 2 + usize::from(u16::from_le_bytes([seq.key[at], seq.key[at + 1]]));
                ends.push(at);
                *self.prefixes.entry(seq.key[..at].to_vec()).or_default() += 1;
            }
            self.whole.insert(seq.key.clone());
            self.clips.push_back(Clip { key: seq.key.clone(), ends, bytes: seq.bytes });
            self.bytes += seq.bytes;
            self.totals.kept += 1;
        }
        self.totals.keep_ns += started.elapsed().as_nanos() as u64;
    }

    fn evict(&mut self) {
        let Some(clip) = self.clips.pop_front() else {
            return;
        };
        for &end in &clip.ends {
            if let Some(n) = self.prefixes.get_mut(&clip.key[..end]) {
                *n -= 1;
                if *n == 0 {
                    self.prefixes.remove(&clip.key[..end]);
                }
            }
        }
        self.whole.remove(&clip.key);
        self.bytes -= clip.bytes;
        self.totals.evicted += 1;
    }

    fn line(&self) -> String {
        let t = &self.totals;
        let mut replays: Vec<u64> = self.replays.iter().copied().collect();
        replays.sort_unstable();
        let at = |p: usize| replays.get((replays.len() * p / 100).min(replays.len().saturating_sub(1))).map_or(0.0, |&v| v as f64 / 1e3);
        let ms = |ns: u64| ns as f64 / 1e6;
        format!(
            "up to {} packets: {} served, {} clean ends, {} diverged (after 1 to 8 packets: {:?}), {} decoded after all; {} kept, {} evicted, {} too long, {} KiB; ms: saved {:.1}, replay {:.1}, lookup {:.1}, copy {:.1}, keeping {:.1}, net {:.1}; replay us: p95 {:.0}, p99 {:.0}, worst {:.0} ({} packets)",
            self.limit,
            t.served,
            t.clean,
            t.diverged,
            t.diverged_after,
            t.replayed,
            t.kept,
            t.evicted,
            t.long,
            self.bytes / 1024,
            ms(t.avoided_ns),
            ms(t.replay_ns),
            ms(t.lookup_ns),
            ms(t.copy_ns),
            ms(t.keep_ns),
            t.net_ns() as f64 / 1e6,
            at(95),
            at(99),
            t.replay_worst_ns as f64 / 1e3,
            t.replay_worst_packets
        )
    }
}

/// One thread's two caches.
struct Model {
    caches: [Cache; LIMITS.len()],
    /// Where a served clip's sound would be copied to.
    out: Vec<f32>,
    packets: u64,
    decode_ns: u64,
    said: Instant,
}

impl Model {
    fn new(threads: usize) -> Model {
        Model {
            caches: LIMITS.map(|limit| Cache::new(limit, BUDGET / threads.max(1))),
            out: Vec::new(),
            packets: 0,
            decode_ns: 0,
            said: Instant::now(),
        }
    }

    /// `pcm` is the whole decoded packet, interleaved, before any trim.
    fn packet(&mut self, seq: &mut Sequence, channels: usize, packet: &[u8], ns: u64, pcm: &[f32]) {
        self.packets += 1;
        self.decode_ns += ns;
        seq.packets += 1;
        seq.unfit |= packet.len() > PACKET_BYTES || pcm.len() > PACKET_FRAMES * channels;
        if seq.packets <= LIMITS[LIMITS.len() - 1] && !seq.unfit {
            if seq.key.is_empty() {
                seq.key.push(channels as u8);
            }
            seq.key.extend_from_slice(&(packet.len() as u16).to_le_bytes());
            seq.key.extend_from_slice(packet);
            seq.bytes += packet.len() + std::mem::size_of_val(pcm);
        }
        for (which, cache) in self.caches.iter_mut().enumerate() {
            cache.packet(seq, which, ns, pcm, &mut self.out);
        }
    }

    fn end(&mut self, seq: &Sequence) {
        for (which, cache) in self.caches.iter_mut().enumerate() {
            cache.end(seq, which);
        }
    }

    fn broken(&mut self, seq: &mut Sequence) {
        seq.unfit = true;
        for (which, cache) in self.caches.iter_mut().enumerate() {
            cache.diverge(&mut seq.state[which]);
        }
    }

    /// Every ten seconds of this thread's work, its totals since it began.
    fn say(&mut self) {
        if self.said.elapsed() < EVERY {
            return;
        }
        self.said = Instant::now();
        let [convert_only, converted, title, refused] = std::array::from_fn(|i| ASIDE[i].load(Ordering::Relaxed));
        tracing::info!(
            "Opus reuse (LARP_OPUS_REUSE_STATS), this thread since it began, elapsed time, not processor time: {} packets decoded in {:.0} ms; left out on all threads: {converted} decoded and converted, {convert_only} converted only, {title} in the title's call, {refused} refused",
            self.packets,
            self.decode_ns as f64 / 1e6
        );
        for cache in &self.caches {
            tracing::info!("Opus reuse, {}", cache.line());
        }
    }
}

thread_local! {
    static MODEL: RefCell<Option<Model>> = const { RefCell::new(None) };
}

fn with(f: impl FnOnce(&mut Model)) {
    MODEL.with_borrow_mut(|model| {
        let model = model.get_or_insert_with(|| {
            let threads = super::super::sound::pool().lanes();
            Model::new(threads)
        });
        f(model);
        model.say();
    });
}

pub(super) fn packet(seq: &mut Sequence, channels: usize, packet: &[u8], ns: u64, pcm: &[f32]) {
    with(|m| m.packet(seq, channels, packet, ns, pcm));
}

/// A reset or deactivation ends the sequence; the next begins empty.
pub(super) fn end(seq: &mut Sequence) {
    let ended = std::mem::take(seq);
    with(|m| m.end(&ended));
}

/// A refused packet, or a decoder whose state is not known.
pub(super) fn broken(seq: &mut Sequence) {
    with(|m| m.broken(seq));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sequence of packets told apart by `ids`, each taking 100 ns.
    fn play(model: &mut Model, ids: &[u32]) -> Sequence {
        let mut seq = Sequence::default();
        for id in ids {
            model.packet(&mut seq, 1, &id.to_le_bytes(), 100, &[0.0; 960]);
        }
        seq
    }

    fn clip(model: &mut Model, ids: &[u32]) {
        let seq = play(model, ids);
        model.end(&seq);
    }

    #[test]
    fn a_repeated_clip_is_served_and_a_long_one_is_not_kept() {
        for (length, served) in [(1, [1, 1]), (4, [4, 4]), (5, [0, 5]), (8, [0, 8]), (9, [0, 0]), (64, [0, 0])] {
            let mut model = Model::new(1);
            let ids: Vec<u32> = (0..length).collect();
            clip(&mut model, &ids);
            clip(&mut model, &ids);
            for (cache, served) in model.caches.iter().zip(served) {
                let t = &cache.totals;
                assert_eq!((t.served, t.avoided_ns), (served, served * 100), "{length} packets");
                assert_eq!((t.replayed, t.diverged, t.clean), (0, 0, u64::from(served > 0)));
                assert_eq!(t.kept, u64::from(length as usize <= cache.limit));
                assert_eq!(t.long, if length as usize > cache.limit { 2 } else { 0 });
            }
        }
    }

    /// Going another way costs every packet served, once, wherever it happens,
    /// past a clip's end too.
    #[test]
    fn a_divergence_charges_what_was_served() {
        for (next, served) in [(&[1u32, 2, 9, 3][..], 2), (&[9, 2, 3], 0), (&[1, 2, 3, 4, 5], 3)] {
            let mut model = Model::new(1);
            clip(&mut model, &[1, 2, 3]);
            clip(&mut model, next);
            let t = &model.caches[0].totals;
            assert_eq!(t.served, served, "{next:?}");
            assert_eq!((t.replayed, t.replay_ns, t.replay_worst_ns), (served, served * 100, served * 100));
            assert_eq!((t.diverged, t.clean), (u64::from(served > 0), 0));
        }
    }

    /// The same packet after another history is not the same clip, a mono
    /// and a stereo stream are not either, and a refused packet ends serving.
    #[test]
    fn identity_is_the_whole_history() {
        let mut model = Model::new(1);
        clip(&mut model, &[1, 2]);
        play(&mut model, &[3, 2]);
        assert_eq!(model.caches[0].totals.served, 0);
        let mut stereo = Sequence::default();
        model.packet(&mut stereo, 2, &1u32.to_le_bytes(), 100, &[0.0; 1920]);
        assert_eq!(model.caches[0].totals.served, 0);
        let mut seq = play(&mut model, &[1]);
        model.broken(&mut seq);
        model.packet(&mut seq, 1, &2u32.to_le_bytes(), 100, &[0.0; 960]);
        model.end(&seq);
        let t = &model.caches[0].totals;
        assert_eq!((t.served, t.replayed, t.kept), (1, 1, 1));
    }

    /// What watching adds to a packet: 20 ms stereo, 48 clips of one to
    /// eight packets in turn, so that most are served:
    /// `cargo test --release -p larp-hle --lib reuse_watch_cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "benchmark"]
    fn reuse_watch_cost() {
        let pcm = vec![0.0f32; 1920];
        let mut packet = [0x5au8; 240];
        let mut model = Model::new(4);
        let mut packets = 0u32;
        let started = Instant::now();
        for i in 0..20_000u32 {
            let mut seq = Sequence::default();
            let which = i % 48;
            for n in 0..1 + which % 8 {
                packet[..4].copy_from_slice(&(which * 8 + n).to_le_bytes());
                model.packet(&mut seq, 2, &packet, 20_000, &pcm);
                packets += 1;
            }
            model.end(&seq);
        }
        let ns = started.elapsed().as_nanos() as f64 / f64::from(packets);
        println!("reuse watching: {ns:.0} ns a packet, both caches");
        for cache in &model.caches {
            println!("{}", cache.line());
        }
    }

    #[test]
    fn a_full_cache_drops_its_oldest_clip() {
        let mut model = Model::new(1);
        // Room for three clips of one packet of 960 samples.
        model.caches[0].budget = 3 * (4 + 960 * 4);
        for id in [1, 2, 3, 4] {
            clip(&mut model, &[id]);
        }
        assert_eq!((model.caches[0].totals.evicted, model.caches[0].bytes), (1, model.caches[0].budget));
        play(&mut model, &[1]);
        assert_eq!(model.caches[0].totals.served, 0);
        play(&mut model, &[2]);
        assert_eq!(model.caches[0].totals.served, 1);
        assert_eq!(model.caches[0].prefixes.len(), 3);
    }
}
