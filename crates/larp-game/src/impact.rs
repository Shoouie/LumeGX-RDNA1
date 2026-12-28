//! What each option weighs on performance: how much, on what, and which end of its choices is the
//! faster one. For the `F10` menu's meter.
//!
//! An estimate from what this repository says and has measured, not a benchmark. The weights:
//! - high: named as one of the largest levers, or it changes the number of pixels drawn many times over;
//! - medium: named as a way to take load off, with no large figure for it;
//! - low: a small cost is stated or measured;
//! - none: nothing in the title reads it;
//! - not measured: no evidence here for how much. What it loads and which end is the faster one are
//!   still said where that much is known.
//!
//! "Players' logs" below: 1691 logs of 1.0.14 (497 PCs, most with an RX 5000 card, so nothing here speaks for
//! ray tracing), read on 24 December 2026. The card's busy time per frame in the 15 s before and after a change
//! in the `F10` menu, at like draw counts, all options fitted together; the range is that of 90 % of resamples of
//! the PCs. Low there: at least 8 PCs and the whole range within 6 % from the lowest choice to the highest.
//! Changes put back came out at -0.3 %. It does not see the processor's time, and options that only cost near
//! water or a mirror are left as not measured.
//!
//! The meter gives rounded estimates with their comparisons. Omit differences whose range
//! crosses zero, and keep whole-frame timings distinct from GPU time. Missing options are unmeasured.

use std::cmp::Ordering;

/// How much an option weighs over the range of its choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Unmeasured,
    None,
    Low,
    Medium,
    High,
}

impl Weight {
    /// The segments of the meter that are filled, of three.
    pub fn bars(self) -> usize {
        match self {
            Weight::Unmeasured | Weight::None => 0,
            Weight::Low => 1,
            Weight::Medium => 2,
            Weight::High => 3,
        }
    }
}

/// Which of an option's choices is the heavier one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Order {
    Unknown,
    /// The larger number.
    Rising,
    /// The smaller number.
    Falling,
    /// The later one here (all the choices, the lightest first).
    Listed(&'static [&'static str]),
    /// Every other one than this; how those compare is not known.
    Least(&'static str),
    /// Those above this number; up to it they weigh the same.
    Above(f64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impact {
    pub key: &'static str,
    pub weight: Weight,
    /// What it mainly loads: `GPU`, `CPU`, `VRAM`.
    pub loads: &'static [&'static str],
    pub order: Order,
    /// Localized comparison and its figures, independent of the overall weight and the PC's own readings.
    pub estimate: Option<(&'static str, &'static [&'static str])>,
}

const fn i(key: &'static str, weight: Weight, loads: &'static [&'static str], order: Order) -> Impact {
    Impact { key, weight, loads, order, estimate: Option::None }
}

/// A graphics option there is no evidence for.
pub const UNKNOWN: Impact = i("", Weight::Unmeasured, &[], Order::Unknown);

const GPU: &[&str] = &["GPU"];
const VRAM: &[&str] = &["VRAM"];
const CPU: &[&str] = &["CPU"];
const GPU_VRAM: &[&str] = &["GPU", "VRAM"];
const CPU_GPU: &[&str] = &["CPU", "GPU"];
/// The title's quality levels.
const QUALITY: &[&str] = &["low", "medium", "high", "ultra"];

use Order::*;
use Weight::*;

/// The options of [`crate::settings::SETTINGS`], each with where its line comes from.
pub const IMPACTS: &[Impact] = &[
    // Its `about` (the targets are sized from it); docs/faq.md 6 and docs/troubleshooting-and-crashes.md
    // (a lower resolution for a full card); docs/environment-variables.md, LARP_RESOLUTION (less VRAM below 4K).
    i("resolution", High, GPU_VRAM, Listed(&["1280x720", "1664x936", "1920x1080", "2560x1440", "3840x2160"])),
    // locales, setting.upscaler_mode.about: "Larger is sharper and uses more graphics memory; smaller is
    // faster"; docs/launcher-profiles.md (what the profiles change first). High for its range, 9 times the pixels
    // from end to end. One step is little where draws are the limit: docs/plano-fps-i3-10105-rx5700xt.md,
    // "Quality e Balanced", 3 to 5 % of a frame at like draw counts, in scenes that were not the same.
    i("upscaler_mode", High, GPU_VRAM, Listed(&["ultra performance", "performance", "balanced", "quality", "native"])),
    // locales, setting.scaling_mode.about: "Lower is faster and softer"; the render size, as above.
    i("scaling_mode", High, GPU, Rising),
    // docs/environment-variables.md, LARP_SHARPENING: above 1 a second pass takes a copy of the picture and "a
    // little time of the card". Nothing is said of off against up to 1.
    i("upscaler_sharpening", Low, GPU, Above(1.0)),
    // CHANGELOG, "Crowd, traffic and draw distance in F10": on the RX 5700 XT the frame grows some 10 ms
    // per thousand draws "on the CPU and the card alike", so fewer things on screen is "the largest lever left".
    // Logs of 1.0.16: 6 % of the card's time from 100 % to 50 % (3 to 9, 50 PCs), and as much of the frame's.
    i("draw_scale", High, CPU_GPU, Rising).estimate("look.impact.step", &["100%", "50%", "−6"]),
    // Their `about` ("to reduce AI, skinning, and draw CPU load in busy areas"; "simulation and draw CPU load") and
    // the same CHANGELOG entry. Medium: only where people or cars are, and docs/analise-rx5700xt-interiores.md,
    // "Densidade na copia do save", has no like for like measurement.
    i("crowd_density", Medium, CPU, Rising),
    i("traffic_density", Medium, CPU, Rising),
    // Its `about`: a level down takes some three quarters off the nearest textures' memory; docs/faq.md 6;
    // docs/environment-variables.md, LARP_TEXTURE_AUTO (past the card's memory, frames take many times longer).
    // Medium: in the logs of 1.0.16 the textures in use shrink by far less than that ([`LOGGED`]).
    i("texture_detail", Medium, VRAM, Listed(&["2 levels down", "1 level down", "full"])),
    // Its `about` (a limit for the textures' memory). Not offered now.
    i("texture_memory", Unmeasured, VRAM, Unknown),
    // docs/faq.md 6 (off for a full card); crates/larp-gpu/src/dlssfg.rs, `stay_through_reset` (some 200 MB at
    // 1920x1080); CHANGELOG, "Frame generation holds the game up less" (it did cost the game's own frames time).
    // That 200 MB is for keeping resources across a reset, not for toggling generation or changing rates.
    i("frame_generation", Medium, GPU_VRAM, Least("off")),
    // CHANGELOG, "Simple lighting": in place of the probes' trace and the lighting set. Players' logs: 0.5 % of the
    // card's time (-1.1 to 2.0, 21 PCs).
    i("lighting", Low, GPU, Listed(&["simple", "normal"])),
    // docs/plano-fps-i3-10105-rx5700xt.md, "CompararAntiLag": 0.0025 ms a frame for the call itself; what the driver
    // does besides was not told apart, so no end is called the faster one.
    i("antilag2", Low, CPU, Unknown),
    // The distance `draw_scale` scales. docs/plano-fps-i3-10105-rx5700xt.md, "Duas rodadas de LOD": 0.5 to 0.25 took
    // some 380 of 5650 draws and 0.7 ms off, so not high.
    i("lod_scale", Medium, CPU_GPU, Rising),
    // Its `about` and docs/environment-variables.md, LARP_FIELD_OF_VIEW: "A wider view draws more and costs frame
    // rate". Logs of 1.0.16: 7 % of the card's time from 90 % to 130 % (0.1 to 14, 12 PCs).
    i("field_of_view", Medium, CPU_GPU, Rising).estimate("look.impact.step", &["90%", "130%", "+7"]),
    // docs/environment-variables.md, LARP_DRAW_SCALE: the grass distance and the small object cull size are parts of
    // it, for fewer draws. Each by itself was not measured.
    i("grass_lod", Unmeasured, CPU_GPU, Rising),
    i("small_cull_threshold", Unmeasured, CPU_GPU, Falling),
    // Graphics options of the first page that nothing here says a cost of.
    i("reflex", Unmeasured, &[], Unknown),
    i("frame_rate", Unmeasured, &[], Unknown),
    i("exposure", Unmeasured, &[], Unknown),
    i("gamma", Unmeasured, &[], Unknown),
    i("motion_blur_limit", Unmeasured, &[], Unknown),
    i("motion_blur_scale", Unmeasured, &[], Unknown),
    // Players' logs: off takes some 8 % of the card's time off against FSR (20 PCs) and 14 % against DLSS (11 PCs).
    // Logs of 1.0.16, FSR at native against off, the same number of pixels: 18 % (12 to 26, 11 PCs).
    i("upscaler", Medium, GPU, Least("off")).estimate("look.impact.upscaler", &["18"]),
    // Players' logs: MVFG against HelixSR 1 % (-5.3 to 3.1, 10 PCs), some 40 MB more for MVFG than for FSR
    // by the layer's own account. Logs of 1.0.16: the same time as FSR (-1.0 to 2.0, 85 PCs), and by the system's count,
    // which has FSR's own memory too, 43 MB less (39 PCs). Too little either way for a figure.
    i("frame_generator", Low, GPU_VRAM, Unknown),
    // Players' logs, the ultra end against the low one: 7.7 % (1.1 to 16.1, 25 PCs) and 148 MB (65 to 217).
    // Of 1.0.16: 9 % (3 to 20, 26 PCs) and 114 MB (43 to 193, 22 PCs).
    i("global_illumination_quality", Medium, GPU_VRAM, Listed(QUALITY)).estimate("look.impact.gi", &["9", "115"]),
    // The same: 369 MB (141 to 693, 10 PCs); the card's time 7.2 % but not settled (-0.5 to 26.3, 18 PCs).
    // Of 1.0.16: 605 MB (296 to 642, 7 PCs).
    i("local_shadow_quality", Medium, GPU_VRAM, Listed(QUALITY)).estimate("look.impact.shadows", &["600"]),
    // The same: 156 MB (8 to 347, 20 PCs); the card's time 4.1 % but not settled (-0.3 to 13.9, 25 PCs).
    // Of 1.0.16: 22 % (9 to 38, 21 PCs, the shadows' own draws counted); the memory not settled (-18 to 160, 18 PCs).
    i("directional_shadow_quality", Medium, GPU_VRAM, Listed(QUALITY)).estimate("look.impact.quality_gpu", &["22"]),
    // Players' logs, low by the rule above; which end is the faster one is within the noise.
    i("taa", Low, GPU, Unknown),
    i("motion_blur", Low, GPU, Unknown),
    i("vignette", Low, GPU, Unknown),
    i("film_grain", Low, GPU, Unknown),
    i("lens_flares", Low, GPU, Unknown),
    i("manual_mip_bias", Low, GPU, Unknown),
    i("reflection_quality", Low, GPU, Unknown),
    i("shadow_soft_shadows", Low, GPU, Unknown),
    i("subsurface_scatter_quality", Low, GPU, Unknown),
    i("alpha_transmission", Low, GPU, Unknown),
    // Logs of 1.0.16: 77 MB from low to ultra (32 to 296, 9 PCs).
    i("deepsurface_quality", Low, GPU_VRAM, Listed(QUALITY)).estimate("look.impact.shadows", &["75"]),
    // The same: 57 MB (30 to 84, 6 PCs). Its time only counts near a mirror and is not settled.
    i("mirror_quality", Low, VRAM, Listed(QUALITY)).estimate("look.impact.shadows", &["55"]),
    i("tessellation", Low, GPU, Unknown),
    // No known reader in the title (also excluded from the modern menu by WITHOUT_READER).
    i("desired_fps", None, &[], Unknown),
    i("graphics_quality_preset", None, &[], Unknown),
    i("texture_quality", None, &[], Unknown),
    i("sharpen_intensity", None, &[], Unknown),
];

/// What one value costs against another, from players' logs of PCs like this one.
struct Logged {
    key: &'static str,
    /// The output these hold for (width, height); none: any.
    output: Option<(u32, u32)>,
    /// Only for the RX 5000, or only for other cards; none: any.
    rx5000: Option<bool>,
    /// Each value: the card's time and its memory in MB, against the first one.
    values: &'static [(&'static str, Option<f32>, Option<i32>)],
}

/// 2100 logs of 1.0.16 that ended without a crash, 674 PCs with a change in `F10`, read on 28 December 2026: the card's
/// busy time per frame in the 20 s before and after the change, at like draw counts; the memory without what streams.
/// Only where at least 5 PCs made the change, the whole range of 90 % of resamples of the PCs is on one side of
/// nothing, and it is more than changes that were none came out at (2 % at 40 PCs, 5 % at 10).
const LOGGED: &[Logged] = &[
    // 93 PCs. Quality 18 to 22 %, balanced 21 to 25, performance 23 to 28, ultra performance 29 to 36 (11 PCs).
    // The memory: 120 PCs of all cards, within 20 to 40 MB.
    Logged {
        key: "upscaler_mode",
        output: Some((1920, 1080)),
        rx5000: Some(true),
        values: &[("native", Some(1.0), Some(0)), ("quality", Some(0.80), Some(-420)), ("balanced", Some(0.77), Some(-450)), ("performance", Some(0.75), Some(-470)), ("ultra performance", Some(0.68), Some(-520))],
    },
    // 13 PCs, RX 6000 and later and NVIDIA. 24 to 29 %, 24 to 31, 33 to 40, 40 to 46.
    Logged {
        key: "upscaler_mode",
        output: Some((1920, 1080)),
        rx5000: Some(false),
        values: &[("native", Some(1.0), Some(0)), ("quality", Some(0.73), Some(-420)), ("balanced", Some(0.72), Some(-450)), ("performance", Some(0.63), Some(-470)), ("ultra performance", Some(0.56), Some(-520))],
    },
    // 23 PCs, the memory 31. 23 to 31 %, 29 to 39, 37 to 45; too few with ultra performance.
    Logged {
        key: "upscaler_mode",
        output: Some((2560, 1440)),
        rx5000: Option::None,
        values: &[("native", Some(1.0), Some(0)), ("quality", Some(0.72), Some(-755)), ("balanced", Some(0.65), Some(-880)), ("performance", Some(0.58), Some(-965))],
    },
    // 138 PCs, FSR's and MVFG's together, which cost the same. The memory by the menu's own measurement, 63 PCs.
    Logged {
        key: "frame_generation",
        output: Some((1920, 1080)),
        rx5000: Option::None,
        values: &[("off", Some(1.0), Some(0)), ("2x", Some(1.09), Some(180)), ("2.5x", Some(1.13), Option::None), ("3x", Some(1.14), Some(180)), ("4x", Some(1.19), Some(190)), ("auto 30", Some(1.09), Some(160)), ("auto 40", Some(1.09), Option::None), ("auto 60", Some(1.15), Some(190))],
    },
    // 21 PCs.
    Logged {
        key: "frame_generation",
        output: Some((2560, 1440)),
        rx5000: Option::None,
        values: &[("off", Some(1.0), Some(0)), ("2x", Some(1.15), Option::None), ("3x", Some(1.23), Option::None), ("4x", Some(1.24), Option::None)],
    },
    // 32 PCs: 4 to 10 %. (DLSS through HelixSR is within 3 % of FSR; off draws another number of pixels.)
    Logged { key: "upscaler", output: Option::None, rx5000: Some(true), values: &[("fsr", Some(1.0), Option::None), ("xess", Some(1.07), Option::None)] },
    // The streamed textures in use: 33 PCs (53 to 108 MB), 15 PCs (91 to 165). The card's time stays within 3 %.
    Logged { key: "texture_detail", output: Option::None, rx5000: Option::None, values: &[("full", Option::None, Some(0)), ("1 level down", Option::None, Some(-80)), ("2 levels down", Option::None, Some(-130))] },
];

/// What `value` of the option `key` costs against `base` on a PC with this output and card, by players' logs: the
/// card's time in percent and its memory in MB. None where no PC like it has been measured.
pub fn logged(key: &str, value: &str, base: &str, output: Option<(u32, u32)>, rx5000: bool) -> (Option<i32>, Option<i32>) {
    let pixels = |(w, h): (u32, u32)| w as f32 * h as f32;
    let like = |of: (u32, u32)| output.is_some_and(|o| (0.85..=1.15).contains(&(pixels(o) / pixels(of))));
    let Some(table) = LOGGED.iter().find(|t| t.key == key && t.rx5000.is_none_or(|r| r == rx5000) && t.output.is_none_or(like)) else {
        return (Option::None, Option::None);
    };
    let of = |text: &str| table.values.iter().find(|v| v.0 == text);
    let (Some(a), Some(b)) = (of(value), of(base)) else { return (Option::None, Option::None) };
    if value == base {
        return (Option::None, Option::None);
    }
    (a.1.zip(b.1).map(|(a, b)| ((a / b - 1.0) * 100.0).round() as i32), a.2.zip(b.2).map(|(a, b)| a - b))
}

/// Rows of the `F10` menu that are not in the settings file, by the menu's own names.
pub const START_IMPACTS: &[Impact] = &[
    // apps/larp-launcher, `console_note`: "Series S: less memory, lower settings"; docs/troubleshooting-and-crashes.md
    // (`series-s.cmd` first for a full card); docs/launcher-profiles.md (Series X with High Quality only).
    i("console", High, GPU_VRAM, Listed(&["series-s", "series-x"])),
    // docs/faq.md 6: "VRAM falls by only part of what is taken away". The default goes by the card, so no end is said.
    i("stream_budget", Medium, VRAM, Rising),
    i("card_budget", Unmeasured, VRAM, Rising),
    // docs/environment-variables.md, LARP_FG_PRESENT_QUEUE: 32 MB more at 1080p, about 50 at 4K.
    i("fg_present_queue", Low, VRAM, Rising).estimate("look.impact.queue", &["32", "50"]),
    // CHANGELOG, "An open F10 menu costs almost nothing": 0.1 ms at 4K was measured for F10, not F9.
    i("perf_overlay", Low, GPU, Least("0")),
];

/// Lines that differ on a card whose rays are traced: the players' logs behind [`IMPACTS`] are nearly all of cards
/// that trace none (20 PCs of such cards, 12 with any change made), and these options are the ones rays do work for.
const TRACED: &[Impact] = &[
    // As before those logs: in place of the probes' trace and the lighting set.
    i("lighting", Medium, GPU, Listed(&["simple", "normal"])),
    i("global_illumination_quality", Unmeasured, GPU_VRAM, Listed(QUALITY)),
    i("reflection_quality", Unmeasured, GPU, Unknown),
];

/// What the option `key` of the settings file weighs, where it is one of graphics; `traced`: on a card whose rays
/// are traced.
pub fn of(key: &str, traced: bool) -> Option<&'static Impact> {
    let own = if traced { TRACED } else { &[] };
    own.iter().chain(IMPACTS).find(|x| x.key == key)
}

/// What the menu's row `key` weighs ([`START_IMPACTS`]).
pub fn of_start(key: &str) -> Option<&'static Impact> {
    START_IMPACTS.iter().find(|x| x.key == key)
}

/// The number a choice's text begins with: `80%`, `2000 MB`, `0.5`, `off` (0), or a part such as `2/3`.
fn number(text: &str) -> Option<f64> {
    if text == "off" {
        return Some(0.0);
    }
    if let Some((a, b)) = text.split_once('/') {
        return Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?);
    }
    text.trim_end_matches(" MB").trim_end_matches('%').parse().ok()
}

impl Impact {
    const fn estimate(mut self, message: &'static str, figures: &'static [&'static str]) -> Self {
        self.estimate = Some((message, figures));
        self
    }

    /// How the choice `now` compares with `other`: greater is heavier. None where that is not known.
    pub fn compare(&self, now: &str, other: &str) -> Option<Ordering> {
        if now == other && self.order != Unknown {
            return Some(Ordering::Equal);
        }
        let numbers = || Some((number(now)?, number(other)?));
        match self.order {
            Unknown => Option::None,
            Rising => numbers().and_then(|(a, b)| a.partial_cmp(&b)),
            Falling => numbers().and_then(|(a, b)| b.partial_cmp(&a)),
            Above(limit) => numbers().map(|(a, b)| (a > limit).cmp(&(b > limit))),
            Listed(list) => {
                let at = |text| list.iter().position(|t| *t == text);
                Some(at(now)?.cmp(&at(other)?))
            }
            Least(least) if other == least => Some(Ordering::Greater),
            Least(least) if now == least => Some(Ordering::Less),
            Least(_) => Option::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Page, SETTINGS};

    #[test]
    fn every_line_is_an_option_and_its_order_knows_every_choice() {
        for (n, x) in IMPACTS.iter().enumerate() {
            let def = SETTINGS.iter().find(|s| s.key == x.key).unwrap_or_else(|| panic!("{} is no option", x.key));
            assert!(IMPACTS[n + 1..].iter().all(|y| y.key != x.key), "{} twice", x.key);
            if let Listed(list) = x.order {
                let (mut a, mut b) = (list.to_vec(), def.choices.iter().map(|c| c.text).collect::<Vec<_>>());
                a.sort_unstable();
                b.sort_unstable();
                assert_eq!(a, b, "{}", x.key);
            }
            if let Least(least) = x.order {
                assert!(def.choices.iter().any(|c| c.text == least), "{}", x.key);
            }
            if matches!(x.order, Rising | Falling | Above(_)) {
                for c in def.choices {
                    assert!(number(c.text).is_some(), "{}: {}", x.key, c.text);
                }
            }
        }
    }

    /// Every option of the first page has a line, or is not one of graphics; an untested one needs none.
    #[test]
    fn no_graphics_option_is_forgotten() {
        const NOT_GRAPHICS: [&str; 6] = ["language", "borderless", "first_person", "darner_mouse", "shader_notice", "sync_interval"];
        for s in SETTINGS.iter().filter(|s| s.page == Page::Picture) {
            assert_ne!(of(s.key, false).is_some(), NOT_GRAPHICS.contains(&s.key), "{}", s.key);
        }
    }

    #[test]
    fn a_card_that_traces_rays_has_its_own_lines() {
        for (key, plain, traced) in [("lighting", Low, Medium), ("global_illumination_quality", Medium, Unmeasured), ("reflection_quality", Low, Unmeasured), ("upscaler", Medium, Medium)] {
            assert_eq!((of(key, false).unwrap().weight, of(key, true).unwrap().weight), (plain, traced), "{key}");
        }
        assert!(of("global_illumination_quality", true).unwrap().estimate.is_none());
        assert!(of("global_illumination_quality", false).unwrap().estimate.is_some());
        assert!(TRACED.iter().all(|x| IMPACTS.iter().any(|y| y.key == x.key)));
    }

    #[test]
    fn the_logged_costs_go_by_the_pc() {
        let (full, wide) = (Some((1920, 1080)), Some((2560, 1440)));
        let mode = |value, base, output, rx5000| logged("upscaler_mode", value, base, output, rx5000);
        assert_eq!(mode("quality", "native", full, true), (Some(-20), Some(-420)));
        assert_eq!(mode("quality", "native", full, false), (Some(-27), Some(-420)));
        assert_eq!(mode("quality", "native", wide, true), (Some(-28), Some(-755)));
        assert_eq!(mode("native", "quality", full, true), (Some(25), Some(420)));
        // Nothing for what was not measured: 4K, ultra performance at 1440p, the value itself, an own scale.
        assert_eq!(mode("quality", "native", Some((3840, 2160)), true), (Option::None, Option::None));
        assert_eq!(mode("ultra performance", "native", wide, true), (Option::None, Option::None));
        assert_eq!(mode("native", "native", full, true), (Option::None, Option::None));
        assert_eq!(mode("0.6", "native", full, true), (Option::None, Option::None));
        assert_eq!(mode("quality", "native", Option::None, true), (Option::None, Option::None));
        assert_eq!(logged("upscaler", "xess", "fsr", Option::None, false), (Option::None, Option::None));
        for t in LOGGED {
            let def = SETTINGS.iter().find(|s| s.key == t.key).unwrap();
            assert!(t.values.iter().all(|v| def.choices.iter().any(|c| c.text == v.0)), "{}", t.key);
        }
    }

    #[test]
    fn the_faster_end_is_the_right_one() {
        use Ordering::*;
        let cmp = |key: &str, a, b| of(key, false).unwrap().compare(a, b);
        assert_eq!(cmp("resolution", "1280x720", "1920x1080"), Some(Less));
        assert_eq!(cmp("upscaler_mode", "native", "performance"), Some(Greater));
        assert_eq!(cmp("scaling_mode", "1/2", "2/3"), Some(Less));
        assert_eq!(cmp("draw_scale", "90%", "100%"), Some(Less));
        assert_eq!(cmp("texture_detail", "1 level down", "full"), Some(Less));
        assert_eq!(cmp("lighting", "simple", "normal"), Some(Less));
        assert_eq!(cmp("small_cull_threshold", "4", "1"), Some(Less));
        assert_eq!(cmp("upscaler_sharpening", "0.4", "off"), Some(Equal));
        assert_eq!(cmp("upscaler_sharpening", "1.5", "off"), Some(Greater));
        assert_eq!(cmp("frame_generation", "auto 30", "off"), Some(Greater));
        assert_eq!(cmp("frame_generation", "auto 30", "2x"), Option::None);
        assert_eq!(cmp("taa", "1", "0"), Option::None);
        assert_eq!(cmp("resolution", "800x600", "1920x1080"), Option::None);
    }
}
