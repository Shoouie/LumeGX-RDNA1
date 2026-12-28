//! Parts of the translator that name the programs they change, each behind a switch of its own,
//! on RDNA 1 (RX 5000) alone but for [`Part::RoomCells`], which is for every card ([`Part::holds_here`]): three are on there unless their switch is `0`, the others are tried
//! one by one and off unless it is `1` ([`List::usual`]).
//!
//! A switch that is part of the global key ([`crate::SWITCHES`]) makes every program again.
//! These name the programs they change ([`LISTS`], data beside the rules by hash), and the key
//! of a kept translation takes the part of its own program ([`super::by_hash::rules_for`]):
//! turning one on makes its programs again and no other, turning it off finds what was kept.
//! No program is in two lists (a test holds them to it), so whatever is on together, each
//! program has the form it has with its one part alone.

use super::by_hash;

/// What is done differently for a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Joins a branch's region shares with code outside it split, as
    /// [`super::structured_exits`], in the programs of car paint, mirrors and eyes that need
    /// more registers than the card has.
    CarExits = 1,
    /// The same in big programs that kill pixels ([`super::kill_splits`]).
    KillSplits = 2,
    /// Lanes past the loop limit leave by the loop's own exit ([`super::loop_exits`]), and
    /// what [`Part::AlikeReads`] does in the programs that then have no discard left.
    LoopExits = 3,
    /// First-lane reads of what every lane holds alike left out (`bitcode::lanes`).
    AlikeReads = 4,
    /// Loads of three dwords through a typed view of a fixed table place made one dword at a
    /// time ([`super::BY_DWORDS`]): the host needs no view that begins off an element of its
    /// buffer then, which it has no lawful way to make on a card without views by byte offset.
    BoxDwords = 5,
    /// The loops of the tiled light over a pixel's lights bounded by what the light volume and a light's
    /// record can hold, with no limit of ours beside the title's own tests ([`super::lightwalk`]).
    LightWalk = 6,
    /// [`Part::LightWalk`] for the other programs of the tiled light with the same loops, by a switch of their own.
    LightWalks = 7,
    /// The question whether a cell around a probe's place is empty asked by 8 reads side by side instead of a tree of
    /// branches ([`by_hash::ROOM_CELLS_CODE`]).
    RoomCells = 8,
}

struct List {
    part: Part,
    switch: &'static str,
    /// Whether it is on where its switch is not set.
    usual: bool,
    /// Sorted.
    programs: &'static [u64],
}

const LISTS: [List; 8] = [
    List { part: Part::CarExits, switch: "LARP_CAR_EXITS", usual: false, programs: include!("by_hash/car_exits.rs") },
    List { part: Part::KillSplits, switch: "LARP_KILL_SPLITS", usual: true, programs: include!("by_hash/kill_splits.rs") },
    List { part: Part::LoopExits, switch: "LARP_LOOP_EXITS", usual: true, programs: include!("by_hash/loop_exits.rs") },
    List { part: Part::AlikeReads, switch: "LARP_ALIKE_READS", usual: true, programs: include!("by_hash/alike_reads.rs") },
    // cascadeshadows_classify:CS_ShadowTileClassify, which reads the boxes of the interiors.
    List { part: Part::BoxDwords, switch: "LARP_BOX_DWORDS", usual: false, programs: &[0x9991_e29f_eaa2_6e3e] },
    // TL_PS_NoDir_PBR_MATERIAL_TRANSLUCENCY, the draw one player's RX 5600 XT stopped at three times.
    List { part: Part::LightWalk, switch: "LARP_LIGHT_WALK", usual: false, programs: &[0x1702_071f_810b_ed34] },
    List { part: Part::LightWalks, switch: "LARP_LIGHT_WALKS", usual: false, programs: include!("by_hash/light_walks.rs") },
    // CS_ScreenProbes_ActivateRays: which rays the screen probes of the title's ray-traced light send.
    List { part: Part::RoomCells, switch: "LARP_ROOM_CELLS", usual: false, programs: &[by_hash::ROOM_CELLS] },
];

/// The lists turned on beside the switches ([`turn_on`]), a bit each.
static TURNED_ON: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Turns on the list of `switch` as `1` does, before the first program is translated.
pub fn turn_on(switch: &str) {
    if let Some(k) = place_of(switch) {
        TURNED_ON.fetch_or(1 << k, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Whether each list is on by its switch or was turned on, in the order of [`LISTS`]; the card is asked at each use.
fn asked() -> [bool; LISTS.len()] {
    static ASKED: std::sync::OnceLock<[bool; LISTS.len()]> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| {
        let turned = TURNED_ON.load(std::sync::atomic::Ordering::Relaxed);
        std::array::from_fn(|k| turned & 1 << k != 0 || is_on(LISTS[k].usual, std::env::var(LISTS[k].switch).ok().as_deref()))
    })
}

/// A switch's value: `1` on, `0` off, anything else as it is without it.
fn is_on(usual: bool, value: Option<&str>) -> bool {
    match value.map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        _ => usual,
    }
}

fn listed(asked: &[bool; LISTS.len()], h: u64) -> Option<Part> {
    LISTS.iter().zip(asked).find(|(l, on)| **on && l.programs.binary_search(&h).is_ok()).map(|(l, _)| l.part)
}

/// The part of the program of hash `h` ([`by_hash::hash`]) on this host.
pub fn part_of(h: u64) -> Option<Part> {
    listed(&asked(), h).filter(|p| p.holds_here())
}

/// The part of the program being translated on this thread.
pub(super) fn here() -> Option<Part> {
    #[cfg(test)]
    if let Some(part) = TEST_PART.get() {
        return part;
    }
    part_of(by_hash::current_hash())
}

impl Part {
    /// Whether this host's card is one it is for.
    fn holds_here(self) -> bool {
        self == Part::RoomCells || super::lower::host_rdna1()
    }
}

/// How many parts there are.
pub const COUNT: usize = LISTS.len();

impl Part {
    /// Its place among them, from 0.
    pub fn place(self) -> usize {
        LISTS.iter().position(|l| l.part == self).unwrap_or(0)
    }
}

/// The place of the part `switch` turns on.
pub fn place_of(switch: &str) -> Option<usize> {
    LISTS.iter().position(|l| l.switch == switch)
}

/// [`part_of`] of a container.
pub fn of_container(container: &[u8]) -> Option<Part> {
    part_of(by_hash::hash(&crate::Container::parse(container).ok()?))
}

/// The switches that are on and have a part on this host, with how many programs each lists.
pub fn on() -> Vec<(&'static str, usize)> {
    LISTS.iter().zip(asked()).filter(|(l, on)| *on && l.part.holds_here()).map(|(l, _)| (l.switch, l.programs.len())).collect()
}

/// Whether the part of `switch` is on for its programs on this host.
pub fn is_on_here(switch: &str) -> bool {
    on().iter().any(|(s, _)| *s == switch)
}

/// The switches that are set to `1` and do nothing on this host.
pub fn without_effect() -> Vec<&'static str> {
    LISTS.iter().filter(|l| !l.part.holds_here() && std::env::var(l.switch).is_ok_and(|v| v.trim() == "1")).map(|l| l.switch).collect()
}

#[cfg(test)]
thread_local! {
    /// Tests: [`here`] on this thread, in place of the switches, the lists and the card.
    pub(crate) static TEST_PART: std::cell::Cell<Option<Option<Part>>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_are_sorted_and_no_program_is_in_two() {
        let mut all = std::collections::HashSet::new();
        for l in &LISTS {
            assert!(l.programs.is_sorted_by(|a, b| a < b), "{}", l.switch);
            for h in l.programs {
                assert!(all.insert(h), "{h:016x} is in {} and in another list", l.switch);
            }
        }
    }

    /// Three are on where nothing is set and `0` takes each back; the others wait for a `1`.
    #[test]
    fn what_is_on_without_a_switch() {
        let usual: Vec<_> = LISTS.iter().filter(|l| is_on(l.usual, None)).map(|l| l.switch).collect();
        assert_eq!(usual, ["LARP_KILL_SPLITS", "LARP_LOOP_EXITS", "LARP_ALIKE_READS"]);
        for l in &LISTS {
            assert!(is_on(l.usual, Some(" 1 ")) && !is_on(l.usual, Some("0")));
            assert_eq!(is_on(l.usual, Some("")), l.usual);
        }
    }

    /// What is on together gives each program the part it has alone.
    #[test]
    fn a_program_has_one_part_whatever_is_on() {
        let alone = |k: usize| std::array::from_fn(|i| i == k);
        for (k, l) in LISTS.iter().enumerate() {
            for &h in l.programs {
                assert_eq!(listed(&[true; LISTS.len()], h), Some(l.part));
                assert_eq!(listed(&alone(k), h), Some(l.part));
                assert_eq!(listed(&[false; LISTS.len()], h), None);
            }
        }
    }

    /// The code of `Part::RoomCells`, walked instruction by instruction: it answers for every way the 8 cells can lie about the
    /// edges of the grid and be set, and goes on where the tree it stands for ends.
    #[test]
    fn the_eight_cells_side_by_side_answer_as_asked_one_by_one() {
        // each: x, y, z, across, up, level, flags, the answer, the end of the tree
        let names = [("s80", "s90", "s18", "s92", "s93", "s75", "s27", "v20", 0x2a068), ("s75", "s26", "s18", "s84", "s85", "s27", "s24", "v17", 0x50708)];
        for (rule, (x, y, z, d, h, c, f, out, end)) in by_hash::ROOM_CELLS_CODE.iter().zip(names) {
            assert!(rule.from + 4 * rule.words.len() <= rule.to);
            // (behind it the program's end, wherever the jump goes)
            let bytes: Vec<u8> = rule.words.iter().copied().chain(std::iter::repeat(0xBF81_0000)).take(rule.len / 4).flat_map(u32::to_le_bytes).collect();
            let text: Vec<(usize, String)> = crate::gfx10::decode(&bytes).unwrap().iter().map(|i| (i.offset, i.text(false))).filter(|t| t.0 < 4 * rule.words.len()).collect();
            let (across, up) = (3u32, 2u32);
            let edge = |n: u32| [0, n - 1, n, u32::MAX];
            for (n, at) in (0..64).map(|n| (n, [edge(across)[n & 3], edge(across)[n >> 2 & 3], edge(up)[n >> 4]])) {
                for empty in 0..2 * across * across * up {
                    let cell = |i: u32| if i == empty { 0xdfff_ffff } else { 0x2000_0000 | i };
                    let mut r: std::collections::HashMap<String, u32> = Default::default();
                    let level = (n % 2) as u32;
                    for (k, v) in [(x, at[0]), (y, at[1]), (z, at[2]), (d, across), (h, up), (c, level), (f, 5)] {
                        r.insert(k.into(), v);
                    }
                    let (mut scc, mut pc, mut gone) = (false, 0usize, None);
                    for (offset, line) in &text {
                        let (op, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
                        let o: Vec<&str> = rest.split(',').map(str::trim).collect();
                        let v = |k: usize| {
                            let t = o[k].trim_start_matches("lit(").trim_end_matches(')');
                            match t.strip_prefix("0x") {
                                Some(hex) => u32::from_str_radix(hex, 16).unwrap(),
                                None => t.parse().unwrap_or_else(|_| *r.get(t).unwrap_or(&0)),
                            }
                        };
                        let new = match op {
                            "s_mul_i32" => v(1).wrapping_mul(v(2)),
                            "s_add_i32" => v(1).wrapping_add(v(2)),
                            "s_or_b32" => v(1) | v(2),
                            "s_and_b32" | "v_and_b32" => v(1) & v(2),
                            "v_or3_b32" => v(1) | v(2) | v(3),
                            "s_cselect_b32" => v(if scc { 1 } else { 2 }),
                            "s_brev_b32" => v(1).reverse_bits(),
                            "v_mov_b32" | "v_readfirstlane_b32" => v(1),
                            "buffer_load_format_x" => cell(v(1)),
                            "s_cmp_le_u32" => {
                                scc = v(0) <= v(1);
                                continue;
                            }
                            "s_cmp_eq_u32" => {
                                scc = v(0) == v(1);
                                continue;
                            }
                            "s_getpc_b64" => {
                                pc = rule.from + offset + 4;
                                continue;
                            }
                            "s_add_u32" => {
                                pc += v(2) as usize;
                                continue;
                            }
                            "s_setpc_b64" => {
                                gone = Some(pc);
                                continue;
                            }
                            "s_load_dwordx4" | "s_waitcnt" | "s_addc_u32" => continue,
                            _ => panic!("{line}"),
                        };
                        r.insert(o[0].into(), new);
                    }
                    let asked = (0..8u32).any(|k| {
                        let [a, b, e] = [at[0].wrapping_add(k & 1), at[1].wrapping_add(k >> 1 & 1), at[2].wrapping_add(k >> 2)];
                        a < across && b < across && e < up && cell(((level * across + a) * across + b) * up + e) & 1 << 29 == 0
                    });
                    assert_eq!(r[out], if asked { 13 } else { 5 }, "{at:?}, the empty cell {empty}");
                    assert_eq!(gone, Some(end));
                }
            }
        }
    }
}
