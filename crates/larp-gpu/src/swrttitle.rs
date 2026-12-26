//! `LARP_SWRT_LIGHT=title`: what our own rays meet in a room (`crate::swrt`) is lit by the title's own program for the hits of its
//! irradiance cache, not by light of ours. The passes are in `screenprobes/title.rs` and `swrt_title.hlsli`. Nothing here is asked
//! without `LARP_SWRT`.
use std::sync::OnceLock;

/// `CS_IrradianceCache_Shade`, the program that lights them.
pub(crate) const SHADE: &str = "a53a7977fe762268";
/// An object that stands in no room, as the title's records say it.
pub(crate) const NO_ROOM: u32 = 0x1FFD;
/// The probes a frame there is room for (the shader's `TITLE_PROBES`), and the most asked for on surfaces: twice as many may come,
/// and those on what moves.
pub(crate) const PROBES: u32 = 2048;
pub(crate) const MOST: u32 = (PROBES - MOVING) / 2;
/// The most on what moves that are traced in a frame: with rays of their own (`CACHE_MOVING`); fewer with places (`FIGURE_PICKED`).
const MOVING: u32 = 1024;
// (So the list can hold no more than there is room for. The shaders pass over whatever is past it all the same, and the title's program
// reads and writes our buffers by views of their size.)
const _: () = assert!(MOVING + 2 * MOST <= PROBES && MOST >= 320);

/// Whether the light the rays bring home is summed up for the log (`LARP_SWRT_LIGHT_LOG=1`): one frame of 64 then has the lamps' alone.
pub(crate) fn summed() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    on() && *ON.get_or_init(|| std::env::var("LARP_SWRT_LIGHT_LOG").is_ok_and(|v| v.trim() == "1"))
}

/// What the switches ask for: the rooms' light by the title (`LARP_SWRT_LIGHT=title`), and our rays' ends in its world probes
/// (`LARP_SWRT_WORLD=1`). Read here and nowhere else, by [`settle`] and, before there is a device, by [`may`].
fn asked(var: impl Fn(&str) -> Option<String>) -> (bool, bool) {
    let light = var("LARP_SWRT_LIGHT").unwrap_or_default();
    let title = light.trim() == "title";
    if !title && !light.trim().is_empty() {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!("software rays: LARP_SWRT_LIGHT={light} is not understood (title)"));
    }
    (title, title && var("LARP_SWRT_WORLD").is_some_and(|v| v.trim() == "1"))
}
fn of_run() -> (bool, bool) {
    asked(crate::lightset::var)
}

/// What becomes of what is asked for, where our rays run or not.
fn answer((light, world): (bool, bool), runs: bool) -> (bool, bool) {
    (light && runs, light && runs && world)
}
/// The answer with the set of switches on or off and none set by itself, for tests of what goes by it.
#[cfg(test)]
pub(crate) fn of_set(on: bool, runs: bool) -> (bool, bool) {
    answer(asked(|name| crate::lightset::value(name, None, on)), runs)
}

/// The run's one answer, for both.
static SETTLED: OnceLock<(bool, bool)> = OnceLock::new();
/// The host device is made and nothing is translated yet: whether the title lights our hits in this run is settled, for all that ask:
/// this layer, the translator's changes to the title's own programs, the keys of what is translated and the list of made pipelines.
pub(crate) fn settle(caps: &crate::caps::Caps) {
    crate::swrt::card(caps);
    let (light, world) = *SETTLED.get_or_init(|| {
        let (light, world) = of_run();
        // (`cached` asks whether our rays run at all.)
        answer((light, world), light && crate::swrt::cached())
    });
    larp_shader::emit::set_title_light(light, world);
    crate::lightset::say(light);
    if light {
        tracing::info!("software rays: what they meet in a room is lit by the title's own program; no light of ours is added there (LARP_SWRT_LIGHT=title)");
    }
    if world {
        tracing::info!("software rays: rooms' rays end where the title's do, in its world probes, which our tree fills (LARP_SWRT_WORLD=1)");
    }
}

/// Whether that is settled yet: a choice for the whole run waits for it.
pub(crate) fn settled() -> bool {
    SETTLED.get().is_some()
}
/// Whether the rooms' light is the title's.
pub(crate) fn on() -> bool {
    SETTLED.get().is_some_and(|s| s.0)
}
/// Whether rooms' rays end in its world probes.
pub(crate) fn world() -> bool {
    SETTLED.get().is_some_and(|s| s.1)
}
/// Whether it may be, before there is a device to say: what is only noted for it is noted then.
pub(crate) fn may() -> bool {
    SETTLED.get().map_or_else(|| crate::swrt::wanted() && of_run().0, |s| s.0)
}
/// The answer as part of what a list of made pipelines is good for (`crate::pipeline`).
pub(crate) fn stamp() -> String {
    word((on(), world()))
}
fn word((light, world): (bool, bool)) -> String {
    format!("rooms lit by the title {light}, its world probes {world}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_answer_for_all_that_ask() {
        let of = |set: &'static [(&str, &str)]| asked(|name| set.iter().find(|s| s.0 == name).map(|s| s.1.to_owned()));
        assert_eq!(of(&[]), (false, false));
        assert_eq!(of(&[("LARP_SWRT_LIGHT", " title ")]), (true, false));
        assert_eq!(of(&[("LARP_SWRT_LIGHT", "title"), ("LARP_SWRT_WORLD", "1")]), (true, true));
        assert_eq!(of(&[("LARP_SWRT_LIGHT", "own"), ("LARP_SWRT_WORLD", "1")]), (false, false), "nothing without the light");
        let words = [word((false, false)), word((true, false)), word((true, true))];
        assert!(words[0] != words[1] && words[1] != words[2] && words[0] != words[2]);
        // Nobody else reads the two switches (but the set they are part of, for this one).
        fn rust(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    rust(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let (here, mut files) = (std::path::Path::new(env!("CARGO_MANIFEST_DIR")), Vec::new());
        rust(&here.join("src"), &mut files);
        rust(&here.join("../larp-shader/src"), &mut files);
        for file in files.iter().filter(|f| !f.ends_with("swrttitle.rs") && !f.ends_with("lightset.rs")) {
            let text = std::fs::read_to_string(file).unwrap();
            for name in ["\"LARP_SWRT_LIGHT\"", "\"LARP_SWRT_WORLD\""] {
                assert!(!text.contains(name), "{} reads {name} by itself", file.display());
            }
        }
    }
}
