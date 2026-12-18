// How swimmers and flyers move.

use super::*;
use crate::mob::meadow_tests::{HOME, Meadow, animal, live};
use crate::mob::nav;

const DEEP: Vec3 = Vec3::new(0.5, 8.0, 0.5);

fn bare(name: &str, at: Vec3) -> Entity<()> {
    let mut e = animal(name, at, 3);
    let uids: Vec<u32> = e.m().goals.infos(name).iter().map(|g| g.uid).collect();
    e.m().goals.remove(&uids);
    e.on_ground = false;
    e
}

#[test]
fn fish_swim_along_their_path_and_sink_without_one() {
    let w = Meadow::sea();
    let mut fish = bare("cod", DEEP);
    live(&mut fish, &w, 1);
    nav::move_to(&mut fish, &w, Vec3::new(8.5, 10.0, 0.5), 1.0);
    live(&mut fish, &w, 100);
    assert!(fish.pos.x > 5.0, "swam to {:?}", fish.pos);
    assert!(fish.pos.y > 8.5, "rose to {:?}", fish.pos);
    let mut idle = bare("cod", DEEP);
    live(&mut idle, &w, 60);
    assert!((idle.pos.y - DEEP.y).abs() < 1.0, "floats, {:?}", idle.pos);
}

#[test]
fn fish_flop_on_land() {
    let w = Meadow::default();
    let mut fish = animal("salmon", HOME, 3);
    let mut top = 0.0f64;
    for _ in 0..40 {
        live(&mut fish, &w, 1);
        top = top.max(fish.pos.y);
    }
    assert!(top > 0.2, "flopped {top}");
}

#[test]
fn ghasts_drift_until_something_is_in_the_way() {
    let mut w = Meadow::default();
    let mut ghast = bare("ghast", DEEP);
    ghast
        .m()
        .move_ctl
        .set_wanted(Vec3::new(30.5, 8.0, 0.5), 1.0);
    live(&mut ghast, &w, 60);
    assert!(ghast.pos.x > 3.0, "drifted to {:?}", ghast.pos);
    assert!((ghast.pos.y - DEEP.y).abs() < 0.5, "no gravity");
    for (y, z) in (0..20).flat_map(|y| (-8..9).map(move |z| (y, z))) {
        w.put([10, y, z], "stone");
    }
    let mut stuck = bare("ghast", DEEP);
    let far = Vec3::new(30.5, 8.0, 0.5);
    stuck.m().move_ctl.set_wanted(far, 1.0);
    live(&mut stuck, &w, 20);
    assert_eq!(stuck.m().move_ctl.op, Op::Wait, "gives up");
    assert!((stuck.pos.x - DEEP.x).abs() < 0.1);
}

#[test]
fn vexes_dart_through_walls() {
    let mut w = Meadow::default();
    for (y, z) in (0..20).flat_map(|y| (-8..9).map(move |z| (y, z))) {
        w.put([4, y, z], "stone");
    }
    let mut vex = bare("vex", DEEP);
    vex.m().move_ctl.set_wanted(Vec3::new(8.5, 8.0, 0.5), 1.0);
    live(&mut vex, &w, 60);
    assert!(vex.pos.x > 6.0, "went to {:?}", vex.pos);
    assert_eq!(vex.m().move_ctl.op, Op::Wait);
}

#[test]
fn bees_hover_and_parrots_come_down() {
    let w = Meadow::default();
    let mut bee = bare("bee", DEEP);
    let mut parrot = bare("parrot", DEEP);
    for e in [&mut bee, &mut parrot] {
        e.m().move_ctl.set_wanted(Vec3::new(3.5, 9.0, 0.5), 1.0);
        live(e, &w, 1);
        assert!(e.no_gravity, "{} flies", e.kind.name);
        assert!(e.m().yya > 0.0);
    }
    live(&mut bee, &w, 20);
    live(&mut parrot, &w, 20);
    assert!(bee.no_gravity && !parrot.no_gravity);
    assert!(parrot.pos.y < bee.pos.y);
}

#[test]
fn smooth_swimmers_tilt_toward_their_goal() {
    let w = Meadow::sea();
    let mut dolphin = bare("dolphin", DEEP);
    live(&mut dolphin, &w, 1);
    nav::move_to(&mut dolphin, &w, Vec3::new(9.5, 14.0, 0.5), 1.0);
    let mut tilt = 0.0f32;
    for _ in 0..30 {
        live(&mut dolphin, &w, 1);
        tilt = tilt.min(dolphin.pitch);
    }
    assert!(tilt < -5.0, "looks up, {tilt}");
    assert!(dolphin.pos.y > 9.0, "rose to {:?}", dolphin.pos);
}

#[test]
fn an_axolotl_crawls_on_land_and_swims_in_water() {
    let covered = |w: &Meadow, at: Vec3| {
        let mut e = bare("axolotl", at);
        live(&mut e, w, 2);
        let pace = e.wet_pace(0.5);
        nav::move_to(&mut e, w, at + Vec3::new(9.0, 0.0, 0.0), pace);
        live(&mut e, w, 40);
        e.pos.x - at.x
    };
    let (land, water) = (
        covered(&Meadow::default(), HOME),
        covered(&Meadow::sea(), DEEP),
    );
    assert!(
        land > 0.1 && water > land,
        "{land} on land, {water} in water"
    );
}

#[test]
fn phantoms_glide_toward_their_point() {
    let w = Meadow::default();
    let mut phantom = bare("phantom", DEEP);
    phantom.glide_state().to = Vec3::new(40.5, 12.0, 0.5);
    live(&mut phantom, &w, 100);
    assert!(phantom.pos.x > 10.0, "glided to {:?}", phantom.pos);
    assert!(phantom.pos.y > DEEP.y);
}

#[test]
fn soft_landers_never_fall_hard() {
    for name in ["allay", "bat", "bee", "ghast", "parrot", "phantom"] {
        assert!(lands_softly(name));
    }
    assert!(!lands_softly("cow"));
    assert_eq!(approach(1.0, 2.0, 0.25), 1.25);
    assert_eq!(approach(1.0, 0.9, 0.25), 0.9);
}
