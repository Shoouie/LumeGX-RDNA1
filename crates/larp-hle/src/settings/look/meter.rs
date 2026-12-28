//! What a row weighs on performance (`larp_game::impact`, an estimate): a small mark of three bars beside
//! its name, and in the help at the right a meter with what it loads and whether the value it has, or the one
//! the cursor is on, is lighter or heavier than the default.

use std::cmp::Ordering;

use larp_game::impact::{self, Impact, Weight};
use larp_game::settings::Page;

use super::*;
use crate::settings::vram;

/// The colour of what is lighter than the default (the launcher's `GOOD`).
pub(super) const LIGHTER: Rgb = (86, 224, 176);
/// Of what is heavier.
const HEAVIER: Rgb = NOTE;

/// The width of a row's mark with the gap before it, in the reference's pixels.
const MARK: f32 = 38.0;

#[derive(Clone, Default)]
pub(super) struct Impacts {
    /// For each line of the list, what it weighs, where it is a row of graphics.
    rows: Vec<Option<Weight>>,
    /// The row picked.
    picked: Option<Meter>,
}

#[derive(Clone)]
struct Meter {
    impact: Impact,
    /// How each of its values compares with the default, in the order the help lists them.
    values: Vec<Option<Ordering>>,
    now: usize,
    memory: Memory,
}

/// What a value takes more or less than another: the card's time, its memory, and which way that goes.
#[derive(Clone, Debug, PartialEq)]
struct Cost {
    gpu: Option<String>,
    vram: Option<String>,
    more: Ordering,
}

/// What is known of the card's memory for the row picked (`crate::settings::vram`).
#[derive(Clone, Default)]
struct Memory {
    /// The line under the meter: its text's key; for a slider the figure of each value against the default.
    line: Option<&'static str>,
    totals: Vec<Option<String>>,
    /// Beside each value listed, what it takes more or less than the value the option has.
    figures: Vec<Option<Cost>>,
    /// What players' logs of PCs like this one say of the row (`larp_game::impact::logged`), a line under the meter.
    logged: Option<String>,
}

fn memory(s: &State, item: &Item) -> Memory {
    let &Item::Opt(o) = item else { return Memory::default() };
    let opt = &s.opts[o];
    let key = opt.def.key;
    if opt.env.is_some() || matches!(opt.when(s.live), When::Start(_)) || vram::streamed(key) {
        return Memory::default();
    }
    let context = vram::context(s, key);
    let names: Vec<Option<String>> = picks(opt).iter().map(|&p| vram::name(opt, p)).collect();
    // A slider has no list to stand beside: its line has the value against the first, off.
    let slider = is_slider(opt);
    let from = if slider { names.first().cloned().flatten() } else { vram::name(opt, opt.wanted) };
    let known: Vec<Option<(i32, i32)>> = names
        .iter()
        .map(|to| match (&from, to) {
            (Some(from), Some(to)) if from != to => vram::figure(&context, key, from, to),
            _ => None,
        })
        .collect();
    let (measuring, dropped) = vram::under_way(key);
    let any = known.iter().any(Option::is_some);
    let line = match () {
        () if measuring => Some("look.vram.measuring"),
        () if dropped => Some("look.vram.again"),
        () if any && !slider => Some("look.vram.known"),
        () => None,
    };
    if slider {
        let totals = if measuring || dropped { Vec::new() } else { known.iter().map(|f| f.map(vram::text)).collect() };
        return Memory { line, totals, ..Memory::default() };
    }
    let figures = known.iter().map(|f| f.map(|f| Cost { gpu: None, vram: Some(vram::text(f)), more: (f.0 + f.1).cmp(&0) })).collect();
    Memory { line, figures, ..Memory::default() }
}

/// What stands beside a value: the card's time by players' logs, and its memory as this PC measured it (`own`), else
/// by the logs too.
fn beside(own: Option<Cost>, gpu: Option<i32>, mb: Option<i32>) -> Option<Cost> {
    let own = own.or_else(|| mb.map(|v| Cost { gpu: None, vram: Some(vram::text((v, v))), more: v.cmp(&0) }));
    let Some(gpu) = gpu else { return own };
    Some(Cost { gpu: Some(format!("{gpu:+}%").replace('-', "−")), vram: own.and_then(|o| o.vram), more: gpu.cmp(&0) })
}

/// `memory` with what players' logs of PCs like this one say: the card's time, and its memory where this PC has not
/// measured that itself.
fn costs(s: &State, item: &Item) -> Memory {
    let mut m = memory(s, item);
    let &Item::Opt(o) = item else { return m };
    let opt = &s.opts[o];
    if opt.env.is_some() {
        return m;
    }
    let output = Some(output_size(s));
    let against = |to: &str, from: &str| impact::logged(opt.def.key, to, from, output, larp_gpu::card_is_rx5000());
    let now = vram::name(opt, opt.wanted);
    if is_slider(opt) {
        // Its value now, against off; the measured line below has this PC's own memory.
        let at = s.menu.look.choosing.map_or(Some(opt.wanted), |n| picks(opt).get(n).copied());
        let to = at.and_then(|p| vram::name(opt, p));
        let from = picks(opt).first().and_then(|&p| vram::name(opt, p));
        if let (Some(to), Some(from)) = (to, from) {
            let (gpu, mb) = against(&to, &from);
            m.logged = beside(None, gpu, mb).map(|cost| {
                let parts: Vec<String> = [("GPU", cost.gpu), ("VRAM", cost.vram)].into_iter().filter_map(|(of, v)| Some(format!("{of} {}", v?))).collect();
                larp_core::i18n::format("look.impact.logged_off", &[&parts.join(", ")])
            });
        }
        return m;
    }
    let Some(now) = now else { return m };
    let own = std::mem::take(&mut m.figures);
    let mut any = false;
    m.figures = picks(opt)
        .iter()
        .enumerate()
        .map(|(n, &p)| {
            let own = own.get(n).cloned().flatten();
            let (gpu, mb) = vram::name(opt, p).map_or((None, None), |to| against(&to, &now));
            any |= gpu.is_some() || (mb.is_some() && own.is_none());
            beside(own, gpu, mb)
        })
        .collect();
    m.logged = any.then(|| t("look.impact.logged").to_owned());
    m
}

fn impact_of(s: &State, item: &Item) -> Option<&'static Impact> {
    match *item {
        Item::Opt(o) => {
            let def = s.opts[o].def;
            impact::of(def.key, !larp_gpu::probes_lit_here()).or((def.page == Page::Untested).then_some(&impact::UNKNOWN))
        }
        Item::Start(i) => impact::of_start(crate::settings::extra::STARTS[i].key),
        Item::Console => impact::of_start("console"),
        _ => None,
    }
}

/// The texts of the item's values as the settings file has them, and its default's where that is known.
fn texts(s: &State, item: &Item) -> (Vec<String>, Option<String>) {
    match *item {
        Item::Opt(o) => {
            let opt = &s.opts[o];
            let default = default_choice(opt).map(|i| opt.def.choices[i].text.to_owned()).or_else(|| opt.title.map(|v| opt.number(v)));
            let values = match &opt.env {
                Some((text, _)) => vec![text.clone()],
                None => picks(opt).iter().map(|p| p.map_or_else(|| default.clone().unwrap_or_default(), |i| opt.def.choices[i].text.to_owned())).collect(),
            };
            (values, default)
        }
        Item::Start(i) => {
            let values = crate::settings::extra::STARTS[i].values;
            (crate::settings::extra::listed(s, i).iter().map(|&j| values[j].0.to_owned()).collect(), Some(values[0].0.to_owned()))
        }
        // (The console's default is not the same with every launcher: nothing to compare with.)
        _ => (Vec::new(), None),
    }
}

/// The marks of a tab's lines and the meter of its row `at`.
pub(super) fn of(s: &State, tab: &Tab, at: usize) -> Impacts {
    let rows = tab
        .sections
        .iter()
        .flat_map(|section| std::iter::once(None).chain(section.items.iter().map(|i| impact_of(s, i).map(|x| x.weight))))
        .collect();
    let picked = super::rows(tab).get(at).and_then(|item| {
        let impact = *impact_of(s, item)?;
        let (values, default) = texts(s, item);
        let values = values.iter().map(|v| default.as_ref().filter(|d| !d.is_empty()).and_then(|d| impact.compare(v, d))).collect();
        Some(Meter { impact, values, now: values_of(s, item).map_or(0, |v| v.1), memory: if impact.weight == Weight::None { Memory::default() } else { costs(s, item) } })
    });
    Impacts { rows, picked }
}

/// A small arrow at `(x, y)`: down and green for lighter, up and warm for heavier, nothing for the same.
fn arrow(c: &mut Canvas, geo: Geo, x: f32, y: f32, than_default: Ordering) {
    let (dy, rgb) = match than_default {
        Ordering::Less => (geo.s(3.0), LIGHTER),
        Ordering::Greater => (-geo.s(3.0), HEAVIER),
        Ordering::Equal => return,
    };
    let (w, t) = (geo.s(5.0), geo.s(2.4).max(1.2));
    c.line((x - w, y - dy), (x, y + dy), t, rgb);
    c.line((x, y + dy), (x + w, y - dy), t, rgb);
}

/// `text`'s font at `px` of the reference, smaller where `room` asks for it.
fn font_for(c: &mut Canvas, geo: Geo, text: &str, px: f32, room: f32) -> Font {
    c.fit_font(text, (BODY_FACE, geo.px(px), 400), room)
}

impl Impacts {
    #[cfg(test)]
    pub(super) fn has_meter(&self) -> bool {
        self.picked.is_some()
    }

    /// The mark of the list's line `line` after its name, which ends at `x`, where there is room for it before
    /// `end`. Where the name and its mark end.
    pub(super) fn draw_mark(&self, c: &mut Canvas, geo: Geo, line: usize, x: f32, mid: f32, end: f32) -> f32 {
        let bars = self.rows.get(line).copied().flatten().map_or(0, Weight::bars);
        if bars == 0 || x + geo.s(MARK) > end {
            return x;
        }
        for n in 0..3 {
            let (left, height) = (x + geo.s(16.0 + 7.0 * n as f32), geo.s(7.0 + 5.0 * n as f32));
            let foot = mid + geo.s(8.0);
            c.rect(left, foot - height, left + geo.s(4.0), foot, if n < bars { ACCENT } else { SWITCH_OFF }, 1.0, true);
        }
        x + geo.s(MARK)
    }

    /// The meter of the row picked, from `y` down between `x0` and `x1` (the reference's pixels), with the value
    /// `choosing` in place of the row's own. How high it is.
    pub(super) fn draw_meter(&self, c: &mut Canvas, geo: Geo, (x0, x1): (f32, f32), y: f32, choosing: Option<usize>) -> f32 {
        let Some(m) = &self.picked else { return 0.0 };
        // What it is, and at the right what it loads, each in a frame.
        let mid = geo.y(y);
        let mut right = geo.x(x1);
        let tag = (HEAD_FACE, geo.px_head(19.0), 400);
        for load in m.impact.loads.iter().rev() {
            let left = right - c.width(load, tag) - geo.s(18.0);
            c.outline(left, mid - geo.s(13.0), right, mid + geo.s(13.0), geo.s(1.5).max(1.0), SWITCH_OFF, 1.0);
            c.text(left + geo.s(9.0), mid, load, tag, SUB);
            right = left - geo.s(8.0);
        }
        let title = t("look.impact.title");
        let font = font_for(c, geo, title, 21.0, right - geo.x(x0) - geo.s(8.0));
        c.text(geo.x(x0), mid, title, font, SUB);
        // The meter and its word, and at the right how the value compares.
        let mid = geo.y(y + 41.0);
        let (step, thick) = (58.0, geo.s(10.0));
        for n in 0..3 {
            let rgb = if n < m.impact.weight.bars() { ACCENT } else { SWITCH_OFF };
            c.capsule(geo.x(x0 + step * n as f32), mid - thick / 2.0, geo.s(step - 6.0), thick, rgb);
        }
        let word = t(match m.impact.weight {
            Weight::Unmeasured => "look.impact.unmeasured",
            Weight::None => "look.impact.none",
            Weight::Low => "look.impact.low",
            Weight::Medium => "look.impact.medium",
            Weight::High => "look.impact.high",
        });
        let left = geo.x(x0 + step * 3.0 + 10.0);
        let comparison = m.values.get(choosing.unwrap_or(m.now)).copied().flatten();
        let mut strong = (BODY_FACE, geo.px(23.0), 600);
        if comparison.is_some() {
            // Leave half the remaining line for the comparison and its arrow.
            strong = c.fit_font(word, strong, (geo.x(x1) - left - geo.s(44.0)) / 2.0);
        }
        c.text(left, mid, word, strong, if m.impact.weight == Weight::Unmeasured { SUB } else { TEXT });
        if let Some(than) = comparison {
            let text = t(match than {
                Ordering::Less => "look.impact.lighter",
                Ordering::Greater => "look.impact.heavier",
                Ordering::Equal => "look.impact.same",
            });
            let from = left + c.width(word, strong) + geo.s(44.0);
            let font = font_for(c, geo, text, 21.0, geo.x(x1) - from);
            let at = geo.x(x1) - c.width(text, font);
            let rgb = match than {
                Ordering::Less => LIGHTER,
                Ordering::Greater => HEAVIER,
                Ordering::Equal => SUB,
            };
            c.text(at, mid, text, font, rgb);
            arrow(c, geo, at - geo.s(16.0), mid, than);
        }
        // The estimate compares fixed endpoints. Only the next line follows the player's choices.
        let mut high = 78.0;
        if let Some((key, figures)) = m.impact.estimate {
            let args: Vec<&dyn std::fmt::Display> = figures.iter().map(|n| n as &dyn std::fmt::Display).collect();
            let text = larp_core::i18n::format(key, &args);
            let font = font_for(c, geo, &text, 21.0, geo.s(x1 - x0));
            c.text(geo.x(x0), geo.y(y + high), &text, font, SUB);
            high += (27.0 * geo.text).max(28.0);
        }
        if let Some(text) = &m.memory.logged {
            let font = (BODY_FACE, geo.px(21.0), 400);
            for l in c.wrap(text, font, geo.s(x1 - x0)) {
                c.text(geo.x(x0), geo.y(y + high), &l, font, SUB);
                high += (27.0 * geo.text).max(28.0);
            }
        }
        let total = m.memory.totals.get(choosing.unwrap_or(m.now)).and_then(Option::as_ref);
        let text = total.map(|mb| larp_core::i18n::format("look.vram.total", &[mb])).or_else(|| m.memory.line.map(|key| t(key).to_owned()));
        if let Some(text) = text {
            let font = (BODY_FACE, geo.px(21.0), 400);
            for l in c.wrap(&text, font, geo.s(x1 - x0)) {
                c.text(geo.x(x0), geo.y(y + high), &l, font, if total.is_some() { TEXT } else { SUB });
                high += (27.0 * geo.text).max(28.0);
            }
        }
        high + 10.0
    }

    /// The widths of the two columns beside the help's list of values, the card's time and its memory (0: none), with
    /// their font.
    fn columns(&self, c: &mut Canvas, geo: Geo) -> (f32, f32, Font) {
        let Some(m) = &self.picked else { return (0.0, 0.0, (BODY_FACE, geo.px(21.0), 600)) };
        let mut font = (BODY_FACE, geo.px(21.0), 600);
        loop {
            let mut widest = |of: fn(&Cost) -> Option<&String>, head: &str| {
                let w = m.memory.figures.iter().flatten().filter_map(of).map(|t| c.width(t, font)).fold(0.0, f32::max);
                if w > 0.0 { w.max(c.width(head, font)) + geo.s(20.0) } else { 0.0 }
            };
            let (gpu, vram) = (widest(|f| f.gpu.as_ref(), "GPU"), widest(|f| f.vram.as_ref(), "VRAM"));
            // At most half the line: the name of the value has the rest.
            if gpu + vram <= geo.s(330.0) || font.1 <= 8 {
                return (gpu, vram, font);
            }
            font.1 -= 1;
        }
    }

    /// The columns' heads at the right of the list's own, which ends at `x1`. How much room the columns take.
    pub(super) fn draw_heads(&self, c: &mut Canvas, geo: Geo, x1: f32, mid: f32) -> f32 {
        let (gpu, vram, font) = self.columns(c, geo);
        let right = geo.x(x1) - geo.s(8.0);
        for (text, width, x) in [("GPU", gpu, right - vram), ("VRAM", vram, right)] {
            if width > 0.0 {
                let w = c.width(text, font);
                c.text(x - w, mid, text, font, SUB);
            }
        }
        if gpu + vram > 0.0 { gpu + vram + geo.s(8.0) } else { 0.0 }
    }

    /// In those columns, what a value takes more or less than the value the option has.
    pub(super) fn draw_figure(&self, c: &mut Canvas, geo: Geo, value: usize, x1: f32, mid: f32) {
        let Some(cost) = self.picked.as_ref().and_then(|m| m.memory.figures.get(value)?.as_ref()) else { return };
        let (_, vram, font) = self.columns(c, geo);
        let right = geo.x(x1) - geo.s(8.0);
        let rgb = match cost.more {
            Ordering::Less => LIGHTER,
            Ordering::Greater => HEAVIER,
            Ordering::Equal => SUB,
        };
        for (text, x) in [(&cost.gpu, right - vram), (&cost.vram, right)] {
            if let Some(text) = text {
                let w = c.width(text, font);
                c.text(x - w, mid, text, font, rgb);
            }
        }
    }

    /// Beside a value in the help's list, whether it is lighter or heavier than the default.
    pub(super) fn draw_value(&self, c: &mut Canvas, geo: Geo, value: usize, x: f32, mid: f32) {
        if let Some(than) = self.picked.as_ref().and_then(|m| m.values.get(value).copied().flatten()) {
            arrow(c, geo, x, mid, than);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{RATES, layout_faults};
    use super::*;

    #[test]
    fn estimates_have_translations_and_use_every_figure() {
        let _one = RATES.lock().unwrap_or_else(|e| e.into_inner());
        for lang in ["en", "de", "es", "fr", "pl", "pt-BR", "tr", "zh-CN", "zh-TW"] {
            larp_core::i18n::initialize(Some(lang));
            for x in impact::IMPACTS.iter().chain(impact::START_IMPACTS) {
                if let Some((key, figures)) = x.estimate {
                    let template = t(key);
                    assert_eq!(template.matches('{').count(), figures.len(), "{lang} {key}");
                    for i in 0..figures.len() {
                        assert!(template.contains(&format!("{{{i}}}")), "{lang} {key}");
                    }
                }
            }
        }
        larp_core::i18n::initialize(Some("en"));
    }

    /// The state with the option `key` at `choice` (none: its default) and its row picked.
    fn picked(key: &str, choice: Option<&str>, text: &str) -> State {
        let mut s = crate::settings::test_state();
        s.menu.values = Some([("text".to_owned(), text.to_owned())].into());
        let o = s.opts.iter().position(|o| o.def.key == key).expect(key);
        s.opts[o].wanted = choice.map(|c| s.opts[o].def.choices.iter().position(|x| x.text == c).expect(c));
        let tabs = tabs(&s);
        let (tab, row) = tabs.iter().enumerate().find_map(|(i, t)| Some((i, rows(t).iter().position(|r| *r == Item::Opt(o))?))).expect(key);
        s.menu.look.row = vec![0; tabs.len()];
        (s.menu.look.tab, s.menu.look.row[tab]) = (tab, row);
        s
    }

    #[test]
    fn the_meter_says_which_way_the_value_goes() {
        let than = |key: &str, choice: Option<&str>| {
            let m = view(&picked(key, choice, "small")).impact.picked.expect(key);
            (m.impact.weight, m.values[m.now])
        };
        assert_eq!(than("draw_scale", None), (Weight::High, Some(Ordering::Equal)));
        assert_eq!(than("draw_scale", Some("60%")), (Weight::High, Some(Ordering::Less)));
        assert_eq!(than("draw_scale", Some("125%")), (Weight::High, Some(Ordering::Greater)));
        assert_eq!(than("texture_detail", Some("1 level down")), (Weight::Medium, Some(Ordering::Less)));
        assert_eq!(than("lighting", Some("simple")), (Weight::Medium, Some(Ordering::Less)));
        // Not known what the title has, or nothing known of the option: nothing said.
        assert_eq!(than("lod_scale", Some("0.5")), (Weight::Medium, None));
        assert_eq!(than("particle_quality", Some("low")), (Weight::Unmeasured, None));
        // The title's own value once it is known.
        let mut s = picked("lod_scale", Some("0.5"), "small");
        s.opts.iter_mut().find(|o| o.def.key == "lod_scale").unwrap().title = Some(1.0);
        let m = view(&s).impact.picked.unwrap();
        assert_eq!(m.values[m.now], Some(Ordering::Less));
    }

    /// The marks stand on their own lines, and an option that is not one of graphics has neither mark nor meter.
    #[test]
    fn the_marks_are_on_their_rows() {
        let v = view(&picked("draw_scale", None, "small"));
        assert_eq!(v.impact.rows.len(), v.lines.len());
        assert_eq!(v.impact.rows[v.picked], Some(Weight::High));
        assert!(v.lines.iter().zip(&v.impact.rows).all(|(l, w)| w.is_none() || matches!(l, Line::Row { .. })));
        assert!(view(&picked("borderless", None, "small")).impact.picked.is_none());
        for x in impact::START_IMPACTS.iter().filter(|x| x.key != "console") {
            let start = &crate::settings::extra::STARTS[crate::settings::extra::start(x.key).expect(x.key)];
            if let impact::Order::Least(least) = x.order {
                assert!(start.values.iter().any(|v| v.0 == least), "{}", x.key);
            }
        }
    }

    /// Every row with a meter, in every language: no text past an edge or over another.
    #[test]
    fn the_meter_holds_in_every_language() {
        let _one = RATES.lock().unwrap_or_else(|e| e.into_inner());
        let mut faults = Vec::new();
        for lang in ["en", "de", "es", "fr", "pl", "pt-BR", "tr", "zh-CN", "zh-TW"] {
            larp_core::i18n::initialize(Some(lang));
            for text in ["small", "xlarge"] {
                let mut s = on(measured(text), "1920x1080");
                let tabs = tabs(&s);
                for (tab, page) in tabs.iter().enumerate() {
                    for (at, item) in rows(page).iter().enumerate() {
                        let Some(impact) = impact_of(&s, item) else { continue };
                        let key = match *item {
                            Item::Opt(o) => s.opts[o].def.key,
                            _ => impact.key,
                        };
                        s.menu.look.tab = tab;
                        s.menu.look.row[tab] = at;
                        for choosing in [None, Some(0)] {
                            if choosing.is_some() && impact.order == impact::Order::Unknown {
                                continue;
                            }
                            s.menu.look.choosing = choosing;
                            let mut v = view(&s);
                            // The test host defaults to tracing rays. Exercise the logged estimates too.
                            if let Some(plain) = impact::of(key, false) {
                                v.impact.picked.as_mut().unwrap().impact = *plain;
                            }
                            for (w, h) in [(1024, 768), (1280, 720), (1920, 1080), (3440, 1440)] {
                                // (The buttons at the foot are not the meter's.)
                                let foot = |f: &String| v.words.buttons.iter().any(|(word, _)| f.contains(word.as_str()));
                                faults.extend(layout_faults(&v, w, h).into_iter().filter(|f| !foot(f)).map(|f| format!("{lang} {text} {w}x{h} {key}: {f}")));
                            }
                        }
                    }
                }
            }
        }
        larp_core::i18n::initialize(Some("en"));
        assert!(faults.is_empty(), "{} faults, first: {:#?}", faults.len(), &faults[..faults.len().min(20)]);
    }

    /// `local_shadow_quality` with the title's own known and what was measured of it here.
    fn measured(text: &str) -> State {
        let mut s = picked("local_shadow_quality", Some("medium"), text);
        s.live = true;
        let context = vram::context(&s, "local_shadow_quality");
        vram::know_for_test(&context, "local_shadow_quality", "low", "medium", &[101, 99]);
        vram::know_for_test(&context, "local_shadow_quality", "high", "medium", &[-198, -201, -240]);
        s
    }

    /// Only what was measured has a figure, against the value the option has; idle rows have no memory line.
    #[test]
    fn the_memory_is_what_was_measured() {
        let memory = |s: &State| view(s).impact.picked.unwrap().memory;
        let m = memory(&measured("small"));
        let texts: Vec<Option<&str>> = m.figures.iter().map(|f| f.as_ref().and_then(|f| f.vram.as_deref())).collect();
        assert_eq!(texts, [None, Some("−100 MB"), None, Some("+200 … +240 MB"), None]);
        assert_eq!(m.line, Some("look.vram.known"));
        let line = |key: &str, live: bool| {
            let mut s = picked(key, None, "small");
            s.live = live;
            let m = memory(&s);
            assert!(m.figures.iter().all(Option::is_none), "{key}");
            m.line
        };
        assert_eq!(line("resolution", true), None);
        assert_eq!(line("water_quality", true), None);
        assert_eq!(line("water_quality", false), None);
    }

    /// `s` on a screen of this size.
    fn on(mut s: State, size: &str) -> State {
        let o = s.opts.iter().position(|o| o.def.key == "resolution").unwrap();
        s.opts[o].wanted = s.opts[o].def.choices.iter().position(|c| c.text == size);
        s
    }

    /// Beside each value what players' logs say of PCs with this output; this PC's own memory comes first.
    #[test]
    fn the_values_have_what_players_logs_say() {
        let _one = RATES.lock().unwrap_or_else(|e| e.into_inner());
        larp_core::i18n::initialize(Some("en"));
        let figures = |s: &State| -> Vec<Option<String>> { view(s).impact.picked.unwrap().memory.figures.into_iter().map(|f| f.map(|f| format!("{} {}", f.gpu.unwrap_or_default(), f.vram.unwrap_or_default()))).collect() };
        let mut s = on(picked("upscaler_mode", Some("quality"), "small"), "2560x1440");
        s.live = true;
        let has = |s: &State, text: &str| figures(s).iter().flatten().any(|f| f == text);
        assert!(has(&s, "+39% +755 MB"), "{:?}", figures(&s));
        assert!(has(&s, "−19% −210 MB"), "{:?}", figures(&s));
        let s = on(s, "3840x2160");
        assert!(figures(&s).iter().all(Option::is_none), "{:?}", figures(&s));
        let own = || Some(Cost { gpu: None, vram: Some("−700 MB".to_owned()), more: Ordering::Less });
        assert_eq!(beside(own(), Some(-28), Some(-755)), own().map(|o| Cost { gpu: Some("−28%".to_owned()), ..o }));
        assert_eq!(beside(own(), None, Some(-755)), own());
        assert_eq!(beside(None, None, None), None);
        let s = on(picked("frame_generation", Some("2x"), "small"), "1920x1080");
        assert_eq!(view(&s).impact.picked.unwrap().memory.logged.as_deref(), Some("Against off: GPU +9%, VRAM +180 MB (players' logs)"));
    }

    /// Pictures of rows with a meter, as .ppm files in the folder `LARP_MENU_METERS`.
    #[test]
    #[ignore = "writes pictures; run with LARP_MENU_METERS"]
    fn meter_pictures() {
        let Some(dir) = std::env::var_os("LARP_MENU_METERS") else { return };
        let _one = RATES.lock().unwrap_or_else(|e| e.into_inner());
        for (n, (key, choice, lang, text, choosing)) in [
            ("draw_scale", Some("60%"), "en", "small", None),
            ("upscaler_mode", Some("native"), "en", "small", None),
            ("upscaler_mode", Some("native"), "de", "xlarge", None),
            ("frame_generation", Some("2x"), "en", "small", None),
            ("global_illumination_quality", None, "en", "small", None),
            ("upscaler_sharpening", Some("1.5"), "en", "small", None),
            ("texture_detail", Some("1 level down"), "de", "xlarge", None),
            ("field_of_view", None, "zh-CN", "medium", None),
            ("reflection_quality", None, "en", "small", None),
            ("local_shadow_quality", Some("medium"), "en", "small", None),
            ("local_shadow_quality", Some("medium"), "de", "xlarge", Some(0)),
            ("upscaler_sharpening", Some("1.5"), "pl", "xlarge", None),
        ]
        .into_iter()
        .enumerate()
        {
            larp_core::i18n::initialize(Some(lang));
            let mut s = if key == "local_shadow_quality" { measured(text) } else { picked(key, choice, text) };
            s = on(s, "1920x1080");
            s.live = true;
            s.menu.look.choosing = choosing;
            let (w, h, px) = paint(&view(&s), 1920, 1080).unwrap();
            let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
            px.iter().for_each(|p| ppm.extend_from_slice(&p[..3]));
            std::fs::write(std::path::Path::new(&dir).join(format!("{n}-{key}-{lang}.ppm")), ppm).unwrap();
        }
        larp_core::i18n::initialize(Some("en"));
    }
}
