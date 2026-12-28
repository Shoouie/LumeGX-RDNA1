//! The two lights a player chooses between (`lighting` in `settings.ini`, the `F10` menu's **Lighting** row, the launcher's
//! **Simple lighting**), and the switches each stands for.
//!
//! - `default`: the game's own ray light. A card with ray tracing traces its rays; on any other the game's trace programs
//!   run as ordinary programs over the structures the game builds ([`OWN_RAYS`]).
//! - `simple`: a flat fill, light on the card's time and memory, on every card ([`FLAT_FILL`]).
//!
//! The switches are read once each, all over the layer, and some of them decide how programs are translated. So a light is
//! put into the environment at the start of the run, before anything reads it ([`choose`]), and another one needs a restart.
//! A variable the player set stays as it is.
//!
//! Where the player chose neither, the card decides: with little memory of its own ([`SMALL`]) it starts with `simple`.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::*;

type Switches = &'static [(&'static str, &'static str)];

/// The default light on a card that traces no rays itself.
const OWN_RAYS: Switches = &[
    ("LARP_RT_LOWERED", "1"),
    ("LARP_FOG_LOCAL_LIGHTS", "1"),
    ("LARP_RAY_QUERIES", "0"),
    ("LARP_RT_PHASE", "run"),
    ("LARP_EMPTY_WALKS", "0"),
    ("LARP_SCREEN_PROBES", "title"),
    ("LARP_SWRT", "0"),
    ("LARP_SWRT_EVERY", "0"),
    ("LARP_RT_RESOLVES", "1"),
    ("LARP_SHADOW_RAYS", "1"),
    ("LARP_AMBIENT_FILL", "0"),
    ("LARP_ROOM_CELLS", "1"),
    ("LARP_FOG_STEPS", "20"),
    ("LARP_PROBE_RAYS", "48"),
    ("LARP_NODE_READS", "1"),
    // (Only where the player takes the indirect light down to its lowest level.)
    ("LARP_LIGHT_LOW_HISTORY", "1"),
];

/// The simple light. That the simple one of our lights is drawn comes from the setting itself (`crate::lighting::ask`): its
/// variable would hold the `F10` row.
const FLAT_FILL: Switches = &[("LARP_RAY_QUERIES", "0"), ("LARP_SIMPLE_FLAT", "1"), ("LARP_SWRT", "0")];

/// What [`choose`] set, for a run this one starts in its place: that one inherits the variables, and would take them for the
/// player's after the light was changed.
const SET: &str = "LARP_LIGHTING_SET";

/// A card with less memory of its own than this has little: those of 6 GB and less, and graphics inside the processor, which
/// have a small part of the PC's memory set aside for them. (No card has 7 GB; one of 8 GB tells a little less than that.)
const SMALL: u64 = 7 << 30;

/// Whether the card's memory asks for the simple light where nothing was chosen.
static BY_CARD: AtomicBool = AtomicBool::new(false);

/// Whether the light of a run whose settings choose none is the simple one. Known once [`choose`] ran.
pub fn simple_by_card() -> bool {
    BY_CARD.load(Relaxed)
}

/// What is known of the card a run uses, before the run has its device.
struct Card {
    name: String,
    memory: u64,
    adapter: IDXGIAdapter1,
    ids: (u32, u32),
}

fn small(memory: u64) -> bool {
    memory < SMALL
}

/// The switches of a light; `traces`: whether the card traces rays itself.
fn switches(simple: bool, traces: bool) -> Switches {
    match (simple, traces) {
        (true, _) => FLAT_FILL,
        (false, true) => &[],
        (false, false) => OWN_RAYS,
    }
}

/// A variable's value where it says anything.
fn said(var: &impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    var(name).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

/// Those of [`switches`] to set beside the variables there are. `traces`, the card's word, and `lowers`, whether this build of
/// the game can run its trace programs as ordinary ones, are asked only where they matter.
fn wanted(
    simple: bool,
    var: impl Fn(&str) -> Option<String>,
    traces: impl FnOnce() -> bool,
    lowers: impl FnOnce() -> bool,
) -> Vec<(&'static str, &'static str)> {
    let lowered = said(&var, "LARP_RT_LOWERED");
    let list = if simple {
        switches(true, false)
    } else {
        match lowered.as_deref() {
            Some("1") => switches(false, false),
            // Told not to run the game's trace programs that way: the rest of the list is of no use without it.
            Some(_) => &[],
            None if said(&var, "LARP_RAY_QUERIES").as_deref() != Some("0") && traces() => switches(false, true),
            None if lowers() => switches(false, false),
            // A build of the game it is not known for would not start with it: our own light stands in.
            None => {
                tracing::warn!("lighting: LARP_RT_LOWERED is not known for this build of the game; our own light stands in for the game's rays");
                &[]
            }
        }
    };
    list.iter().copied().filter(|(name, _)| said(&var, name).is_none()).collect()
}

/// Those of the variables noted in `set` that are still as they were set.
fn inherited(set: &str, var: impl Fn(&str) -> Option<String>) -> Vec<String> {
    set.split(';').filter_map(|p| p.split_once('=')).filter(|(name, value)| var(name).as_deref() == Some(*value)).map(|(name, _)| name.to_owned()).collect()
}

/// Whether the light is the simple one, and whether the card said so: by the variable, else the settings `file`'s choice, else
/// the card's `memory` (none: not known). `LARP_RT_LOWERED=1` by hand asks for the default one as well.
fn chosen(var: &impl Fn(&str) -> Option<String>, file: Option<bool>, memory: impl FnOnce() -> Option<u64>) -> (bool, bool) {
    use crate::lighting::Light;
    if let Some(v) = said(var, "LARP_SCREEN_PROBES_LIGHT") {
        return (Light::for_value(Some(&v)) == Light::Simple, false);
    }
    if let Some(simple) = file {
        return (simple, false);
    }
    let by_card = said(var, "LARP_RT_LOWERED").as_deref() != Some("1") && memory().is_some_and(small);
    (by_card, by_card)
}

/// Puts the light of this run into the environment: `file`, what the settings file chooses (none: nothing), unless
/// `LARP_SCREEN_PROBES_LIGHT` says it; `lowers`: whether `LARP_RT_LOWERED` can be with this build of the game. A line for the start of the run's output.
///
/// # Safety
/// No other thread reads or writes the environment, and nothing has read the switches yet.
pub unsafe fn choose(file: Option<bool>, lowers: impl FnOnce() -> bool) -> String {
    let var = |name: &str| std::env::var(name).ok();
    if let Some(set) = var(SET) {
        for name in inherited(&set, var) {
            // SAFETY: the caller's.
            unsafe { std::env::remove_var(name) };
        }
        // SAFETY: the caller's.
        unsafe { std::env::remove_var(SET) };
    }
    let card = std::cell::LazyCell::new(card);
    let (simple, by_card) = chosen(&var, file, || card.as_ref().map(|c| c.memory));
    BY_CARD.store(by_card, Relaxed);
    if by_card && let Some(c) = &*card {
        tracing::info!(card = %c.name, memory_mb = c.memory >> 20, "lighting: none chosen, and the card has little memory of its own: simple (lighting = normal in settings.ini, or the F10 menu, for the game's ray light)");
    }
    let set = wanted(simple, var, || card.as_ref().is_some_and(card_traces), lowers);
    for (name, value) in &set {
        // SAFETY: the caller's.
        unsafe { std::env::set_var(name, value) };
    }
    let noted: Vec<String> = set.iter().map(|(name, value)| format!("{name}={value}")).collect();
    if !noted.is_empty() {
        // SAFETY: the caller's.
        unsafe { std::env::set_var(SET, noted.join(";")) };
    }
    if simple && said(&var, "LARP_RT_LOWERED").as_deref() == Some("1") {
        tracing::warn!("lighting: simple is chosen, but LARP_RT_LOWERED=1 is set and keeps the game's own ray light; without it the flat fill is drawn");
    }
    line(simple, by_card, &noted)
}

fn line(simple: bool, by_card: bool, set: &[String]) -> String {
    let light = match (simple, by_card) {
        (true, true) => "simple, a flat fill, as the card has little memory and none was chosen",
        (true, false) => "simple, a flat fill",
        (false, _) => "default",
    };
    if set.is_empty() { format!("lighting       {light}") } else { format!("lighting       {light} ({})", set.join(" ")) }
}

/// The card a run uses, before the run has its device: the first one in the order
/// `crate::host` takes them. None where Windows names none.
fn card() -> Option<Card> {
    // SAFETY: plain queries.
    let factory = unsafe { CreateDXGIFactory2::<IDXGIFactory6>(DXGI_CREATE_FACTORY_FLAGS(0)) }.ok()?;
    let (adapter, desc) = (0..)
        // SAFETY: as above.
        .map_while(|n| unsafe { factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(n, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE) }.ok())
        // SAFETY: as above.
        .filter_map(|adapter| unsafe { adapter.GetDesc1() }.ok().map(|d| (adapter, d)))
        .find(|(_, d)| d.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) == 0)?;
    let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
    let name = String::from_utf16_lossy(&desc.Description[..end]);
    Some(Card { name, memory: desc.DedicatedVideoMemory as u64, adapter, ids: crate::amdgen::card_ids(&desc) })
}

/// Whether it traces rays itself. Most cards say it by what they are; any other is asked with a device of its own, let go at
/// once.
fn card_traces(card: &Card) -> bool {
    let known = known_to_trace(card.ids, &card.name);
    let traces = known.unwrap_or_else(|| tier_traces(&card.adapter));
    tracing::info!(card = %card.name, traces, asked = known.is_none(), "lighting: whether the card traces rays itself");
    traces
}

/// By the card's PCI ids and name, where they say it.
fn known_to_trace(ids: (u32, u32), name: &str) -> Option<bool> {
    use crate::amdgen::AmdGen;
    match ids.0 {
        0x1002 => crate::amdgen::of_ids(Some(ids)).map(|g| g != AmdGen::Rdna1),
        // (Every RTX card has ray queries; a GTX card has none, though its driver may offer the older kind of rays.)
        0x10de if name.contains("RTX") => Some(true),
        0x10de if name.contains("GTX") => Some(false),
        _ => None,
    }
}

/// Ray queries need tier 1.1, as `crate::host` asks of the run's own device.
fn tier_traces(adapter: &IDXGIAdapter1) -> bool {
    let mut device: Option<ID3D12Device> = None;
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
    // SAFETY: a device of our own, and a query of it that fills in the structure of the size given.
    unsafe {
        D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut device).is_ok()
            && device.is_some_and(|d| {
                d.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS5, (&raw mut options).cast(), size_of_val(&options) as u32).is_ok()
            })
            && options.RaytracingTier.0 >= D3D12_RAYTRACING_TIER_1_1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(set: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| set.iter().find(|(n, _)| *n == name).map(|(_, v)| (*v).to_owned())
    }

    fn unasked() -> bool {
        panic!("neither the card nor the game is asked")
    }

    #[test]
    fn each_light_has_its_switches_on_each_card() {
        assert_eq!(wanted(false, vars(&[]), || false, || true), OWN_RAYS);
        assert_eq!(wanted(false, vars(&[]), || true, unasked), []);
        // A build of the game that would not start with it.
        assert_eq!(wanted(false, vars(&[]), || false, || false), []);
        // On every card the same, and none is asked.
        assert_eq!(wanted(true, vars(&[]), unasked, unasked), FLAT_FILL);
        // The two never meet: the fill is drawn only without the game's trace programs.
        assert!(FLAT_FILL.iter().all(|(n, _)| *n != "LARP_RT_LOWERED") && OWN_RAYS.iter().all(|(n, _)| *n != "LARP_SIMPLE_FLAT"));
    }

    #[test]
    fn a_variable_set_by_hand_wins_and_an_empty_one_says_nothing() {
        let set = wanted(false, vars(&[("LARP_PROBE_RAYS", "64"), ("LARP_FOG_STEPS", " ")]), || false, || true);
        assert_eq!(set.len(), OWN_RAYS.len() - 1);
        assert!(set.contains(&("LARP_FOG_STEPS", "20")) && set.iter().all(|(n, _)| *n != "LARP_PROBE_RAYS"));
        assert_eq!(wanted(true, vars(&[("LARP_SIMPLE_FLAT", "0")]), unasked, unasked), [("LARP_RAY_QUERIES", "0"), ("LARP_SWRT", "0")]);
        // A card told not to trace is one that does not; one told to run the game's programs is not asked either.
        assert_eq!(wanted(false, vars(&[("LARP_RAY_QUERIES", "0")]), unasked, || true).len(), OWN_RAYS.len() - 1);
        assert_eq!(wanted(false, vars(&[("LARP_RT_LOWERED", "1")]), unasked, unasked).len(), OWN_RAYS.len() - 1);
        // Told not to run them: nothing of the list.
        assert_eq!(wanted(false, vars(&[("LARP_RT_LOWERED", "0")]), unasked, unasked), []);
    }

    /// The variable goes before the file, that before the card; only with neither does the card's memory count.
    #[test]
    fn a_card_with_little_memory_starts_simple_unless_a_light_was_chosen() {
        const GB: u64 = 1 << 30;
        let by_card = |bytes: u64| chosen(&vars(&[]), None, || Some(bytes));
        // 6 GB, as such a card tells it; 4 GB; a processor's graphics with 512 MB, and with none told.
        for bytes in [6 * GB, 6 * GB - (200 << 20), 4 * GB, 512 << 20, 0] {
            assert_eq!(by_card(bytes), (true, true), "{bytes}");
        }
        for bytes in [8 * GB, 8 * GB - (300 << 20), 32 * GB] {
            assert_eq!(by_card(bytes), (false, false), "{bytes}");
        }
        assert_eq!(chosen(&vars(&[]), None, || None), (false, false), "a card that is not known");
        let unasked = || panic!("the card is asked");
        assert_eq!(chosen(&vars(&[]), Some(false), unasked), (false, false));
        assert_eq!(chosen(&vars(&[]), Some(true), unasked), (true, false));
        assert_eq!(chosen(&vars(&[("LARP_SCREEN_PROBES_LIGHT", "default")]), Some(true), unasked), (false, false));
        assert_eq!(chosen(&vars(&[("LARP_SCREEN_PROBES_LIGHT", "simple")]), Some(false), unasked), (true, false));
        assert_eq!(chosen(&vars(&[("LARP_RT_LOWERED", "1")]), None, unasked), (false, false));
    }

    /// A run started in place of another takes back what that one set, not what the player set or has changed since.
    #[test]
    fn a_run_in_anothers_place_takes_back_only_what_that_one_set() {
        let now = vars(&[("LARP_RT_LOWERED", "1"), ("LARP_FOG_STEPS", "10"), ("LARP_SWRT", "0")]);
        assert_eq!(inherited("LARP_RT_LOWERED=1;LARP_FOG_STEPS=20;LARP_ROOM_CELLS=1", now), ["LARP_RT_LOWERED"]);
        assert!(inherited("", vars(&[])).is_empty());
    }

    #[test]
    fn a_card_says_whether_it_traces_by_what_it_is() {
        assert_eq!(known_to_trace((0x1002, 0x731f), "AMD Radeon RX 5700 XT"), Some(false));
        assert_eq!(known_to_trace((0x1002, 0x73ff), "AMD Radeon RX 6600"), Some(true));
        assert_eq!(known_to_trace((0x1002, 0x7550), "AMD Radeon RX 9070 XT"), Some(true));
        assert_eq!(known_to_trace((0x10de, 0x1f08), "NVIDIA GeForce RTX 2060"), Some(true));
        assert_eq!(known_to_trace((0x10de, 0x2184), "NVIDIA GeForce GTX 1660"), Some(false));
        // Asked: a card in the processor, another maker's.
        assert_eq!(known_to_trace((0x1002, 0x15bf), "AMD Radeon 780M Graphics"), None);
        assert_eq!(known_to_trace((0x8086, 0x56a0), "Intel(R) Arc(TM) A770 Graphics"), None);
    }

    #[test]
    fn the_line_names_the_light_and_what_was_set() {
        assert_eq!(line(false, false, &[]), "lighting       default");
        assert_eq!(line(true, false, &["LARP_SWRT=0".to_owned()]), "lighting       simple, a flat fill (LARP_SWRT=0)");
    }
}
