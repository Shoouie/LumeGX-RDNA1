//! The flat fill: a still camera, a turn, a door, a street by night and a cut.

use super::*;

const DOOR: [V3; 4] = [[2.3, 5.07, 0.1], [4.4, 5.07, 0.1], [4.4, 5.07, 2.3], [2.3, 5.07, 2.3]];
/// The house with a door to the street in the window's place.
fn open_house() -> Bench {
    let mut s = house();
    s.solids.remove(9);
    let mut b = Bench::of(Way::Flat, 1.0, s);
    b.openings = vec![DOOR];
    b
}
fn settle(b: &mut Bench, seen: &Seen, frames: u32) -> Vec<f32> {
    for _ in 0..frames {
        b.go(seen, false);
    }
    b.means.clone()
}
fn ev(a: f32, b: f32) -> f32 {
    (a / b).log2()
}

/// A camera that stands still has the same light in every frame, to the bit, once the grid is filled; and the picture's own light has no part in it.
#[test]
#[ignore = "needs a D3D12 device: cargo test --release -p larp-gpu --lib -- --ignored simple::street::flat"]
fn a_still_camera_has_a_still_light() {
    for (name, mut b, eye, yaw) in [("street", Bench::new(Way::Flat, 1.0), FACING.0, FACING.1), ("room", open_house(), [3.0, -2.0, 1.7], 90.0)] {
        let mut seen = b.look(eye, yaw);
        let at = settle(&mut b, &seen, 24);
        assert!(seen.at.iter().zip(&at).all(|(a, m)| a.is_none() || *m > 0.0), "{name}: a probe has no light");
        for f in 0..60 {
            b.go(&seen, false);
            assert!(b.means == at, "{name}: another light {f} frames on");
        }
        std::rc::Rc::get_mut(&mut seen.lit).map(|l| l.iter_mut().for_each(|l| l.0 *= 100.0));
        b.before = None;
        assert!(settle(&mut b, &seen, 4) == at, "{name}: the picture's light is in it");
        println!("{name}: 60 frames the same to the bit; {:.3} ms", b.took);
    }
}

/// A place keeps its light as the camera turns away and back, and has it in the frame of a cut.
#[test]
#[ignore = "needs a D3D12 device: cargo test --release -p larp-gpu --lib -- --ignored simple::street::flat"]
fn a_turn_and_a_cut_leave_a_place_its_light() {
    let mut b = Bench::new(Way::Flat, 1.0);
    let v = both_ways(&mut b);
    for (i, place) in PLACES.iter().enumerate() {
        println!("{place}: facing the sun / away / facing again {:.2} / {:.2} / {:.2}", v[0][i], v[1][i], v[2][i]);
    }
    for i in 0..3 {
        assert!(ev(v[2][i], v[1][i]).abs() < 0.7, "{}: {v:?}", PLACES[i]);
    }
    assert!(v[1][2] < 0.7 * v[1][0], "the awning's shade is pale: {v:?}");
    // From the far side at once, with a grid that has seen nothing.
    let mut b = Bench::new(Way::Flat, 1.0);
    let (facing, away) = (b.look(FACING.0, FACING.1), b.look(AWAY.0, AWAY.1));
    settle(&mut b, &facing, 40);
    b.go(&away, true);
    let first = places(&away, &b.means);
    let settled = b.stay(&away, 60);
    println!("the frame of a cut {first:.2?}, settled {settled:.2?}");
    for i in 0..3 {
        assert!(ev(first[i], settled[i]).abs() < 0.5, "{}: {first:?} then {settled:?}", PLACES[i]);
    }
}

/// A room is lit alike all over but at its door, where the light goes over into the street's without a step; and from both sides alike.
#[test]
#[ignore = "needs a D3D12 device: cargo test --release -p larp-gpu --lib -- --ignored simple::street::flat"]
fn a_door_joins_a_room_to_the_street() {
    let mut b = open_house();
    let mut rows = Vec::new();
    for (name, eye, yaw) in [("from the room", [3.3, -2.5, 1.7], 90.0), ("from the street", [3.3, 9.5, 1.7], -90.0)] {
        let seen = b.look_down(eye, yaw, 20.0);
        let means = settle(&mut b, &seen, 40);
        let mut by: Vec<(f32, f32)> = seen.at.iter().zip(&means).filter_map(|(a, m)| a.filter(|(p, n)| n[2] > 0.9 && p[2] < 0.2 && (2.6..4.1).contains(&p[0]) && (-2.0..8.5).contains(&p[1])).map(|(p, _)| (p[1], *m * K))).collect();
        by.sort_by(|a, b| a.0.total_cmp(&b.0));
        let line: Vec<Option<f32>> = (0..21).map(|i| {
            let y = -2.0 + 0.5 * i as f32;
            let on: Vec<f32> = by.iter().filter(|p| (y..y + 0.5).contains(&p.0)).map(|p| p.1).collect();
            (!on.is_empty()).then(|| on.iter().sum::<f32>() / on.len() as f32)
        }).collect();
        println!("the floor {name}, a half metre each from 7 m inside: {}", line.iter().map(|l| l.map_or("-".into(), |l| format!("{l:.1}"))).collect::<Vec<_>>().join(" "));
        rows.push(line);
    }
    let inside: Vec<f32> = rows[0][..8].iter().flatten().copied().collect();
    let most = inside.iter().copied().fold(0.0, f32::max) / inside.iter().copied().fold(f32::MAX, f32::min);
    assert!(inside.len() > 3 && most < 1.05, "not even inside: {inside:?}");
    // (Within two metres of the door the light rises by a stop or more in each half metre: there it only has to rise.)
    for (i, (a, b)) in rows[0].iter().zip(&rows[1]).enumerate() {
        if let (Some(a), Some(b)) = (a, b) && !(9..16).contains(&i) {
            assert!(ev(*a, *b).abs() < 0.3, "{rows:?}");
        }
    }
    for row in &rows {
        let up: Vec<f32> = row[6..16].iter().flatten().copied().collect();
        assert!(up.windows(2).all(|w| w[1] > 0.95 * w[0]), "{rows:?}");
    }
}

/// By night a street has its own fixed light, no less where it is shut in and no more after a long stay.
#[test]
#[ignore = "needs a D3D12 device: cargo test --release -p larp-gpu --lib -- --ignored simple::street::flat"]
fn a_street_by_night_does_not_climb() {
    let mut b = Bench::new(Way::Flat, 1.0);
    b.cube = cube(&b.card, 0.000002, 0.0, false);
    let seen = b.look(AWAY.0, AWAY.1);
    let first = b.stay(&seen, 20).map(|l| l * K);
    let later = b.stay(&seen, 300).map(|l| l * K);
    println!("by night after 20 frames {first:.4?}, after 320 {later:.4?}");
    assert!(first == later && first.iter().all(|l| *l > 0.01 && *l < 0.2), "{first:?} {later:?}");
}

/// What it costs on this card, the grid's passes with it.
#[test]
#[ignore = "needs a D3D12 device: cargo test --release -p larp-gpu --lib -- --ignored --nocapture simple::street::flat"]
fn what_it_costs() {
    for way in [Way::Flat, Way::Simple] {
        let mut b = Bench::new(way, 1.0);
        b.repeat = 20;
        let seen = b.look(FACING.0, FACING.1);
        let mut took: Vec<f64> = (0..12).map(|_| { b.go(&seen, false); b.took }).collect();
        took.sort_by(f64::total_cmp);
        println!("{way:?}: {:.3} ms a frame for {PROBES} probes", took[6]);
    }
}
