//! Parts of the translator that name the programs they change, each behind a switch of its own,
//! on RDNA 1 (RX 5000) alone: three are on there unless their switch is `0`, the others are tried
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
}

struct List {
    part: Part,
    switch: &'static str,
    /// Whether it is on where its switch is not set.
    usual: bool,
    /// Sorted.
    programs: &'static [u64],
}

const LISTS: [List; 7] = [
    List { part: Part::CarExits, switch: "LARP_CAR_EXITS", usual: false, programs: include!("by_hash/car_exits.rs") },
    List { part: Part::KillSplits, switch: "LARP_KILL_SPLITS", usual: true, programs: include!("by_hash/kill_splits.rs") },
    List { part: Part::LoopExits, switch: "LARP_LOOP_EXITS", usual: true, programs: include!("by_hash/loop_exits.rs") },
    List { part: Part::AlikeReads, switch: "LARP_ALIKE_READS", usual: true, programs: include!("by_hash/alike_reads.rs") },
    // cascadeshadows_classify:CS_ShadowTileClassify, which reads the boxes of the interiors.
    List { part: Part::BoxDwords, switch: "LARP_BOX_DWORDS", usual: false, programs: &[0x9991_e29f_eaa2_6e3e] },
    // TL_PS_NoDir_PBR_MATERIAL_TRANSLUCENCY, the draw one player's RX 5600 XT stopped at three times.
    List { part: Part::LightWalk, switch: "LARP_LIGHT_WALK", usual: false, programs: &[0x1702_071f_810b_ed34] },
    List { part: Part::LightWalks, switch: "LARP_LIGHT_WALKS", usual: false, programs: include!("by_hash/light_walks.rs") },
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
    if !super::lower::host_rdna1() {
        return None;
    }
    listed(&asked(), h)
}

/// The part of the program being translated on this thread.
pub(super) fn here() -> Option<Part> {
    #[cfg(test)]
    if let Some(part) = TEST_PART.get() {
        return part;
    }
    part_of(by_hash::current_hash())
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
    if !super::lower::host_rdna1() {
        return Vec::new();
    }
    LISTS.iter().zip(asked()).filter(|(_, on)| *on).map(|(l, _)| (l.switch, l.programs.len())).collect()
}

/// Whether the part of `switch` is on for its programs on this host.
pub fn is_on_here(switch: &str) -> bool {
    on().iter().any(|(s, _)| *s == switch)
}

/// The switches that are set to `1` and do nothing on this host.
pub fn without_effect() -> Vec<&'static str> {
    if super::lower::host_rdna1() {
        return Vec::new();
    }
    LISTS.iter().filter(|l| std::env::var(l.switch).is_ok_and(|v| v.trim() == "1")).map(|l| l.switch).collect()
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
}
