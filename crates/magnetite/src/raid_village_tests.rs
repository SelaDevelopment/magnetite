// Raids around the villages of a running world.

use super::*;
use crate::game::test_server::TestServer;
use crate::mob_world::tests::world;
use magnetite_data::dims::OVERWORLD;

// Puts the point of a bed at a block.
fn bed(s: &mut TestServer, at: [i32; 3]) {
    let state = magnetite_data::blocks::default_state("red_bed").expect("a bed");
    let head = magnetite_block::state::with(state, "part", "head");
    s.game.dims.cur.pois.changed(at, 0, head);
}

fn claim(s: &mut TestServer, at: [i32; 3]) {
    assert!(s.game.dims.cur.pois.take(at), "a villager claims the bed");
}

fn here(s: &TestServer, id: i32) -> [i32; 3] {
    block_pos(s.game.ent(id).expect("a player"))
}

#[test]
fn only_claimed_points_make_a_village() {
    let (mut s, id, _) = world("raid-claims");
    let at = here(&s, id);
    bed(&mut s, at);
    let spot = at.map(|v| f64::from(v) + 0.5);
    s.game
        .summon("minecraft:villager", spot)
        .expect("a villager");
    assert!(!is_village(&s.game, at), "nobody owns the bed yet");
    claim(&mut s, at);
    assert!(is_village(&s.game, at));
    let corner = at.map(|v| v + 16);
    assert!(is_village(&s.game, corner), "a section across the corner");
    let far = [at[0] + 32, at[1], at[2]];
    assert!(!is_village(&s.game, far));
}

#[test]
fn a_raid_centers_on_the_claimed_points() {
    let (mut s, id, _) = world("raid-center");
    let at = here(&s, id);
    let [x, y, z] = at;
    for p in [at, [x + 10, y, z], [x, y, z + 20]] {
        bed(&mut s, p);
    }
    claim(&mut s, at);
    claim(&mut s, [x + 10, y, z]);
    create_or_extend(&mut s.game, -1, at);
    let raids = &s.game.raids.world(OVERWORLD).raids;
    assert_eq!(raids[0].center, [x + 5, y, z]);
}

#[test]
fn only_a_raid_without_waves_counts_as_triggered() {
    let (mut s, id, _) = world("raid-trigger");
    let at = here(&s, id);
    bed(&mut s, at);
    claim(&mut s, at);
    create_or_extend(&mut s.game, -1, at);
    for line in [
        "effect give @a minecraft:raid_omen 100",
        "scoreboard objectives add raids minecraft.custom:minecraft.raid_trigger",
    ] {
        s.game.run_console_capture(line);
    }
    let triggered = |s: &mut TestServer, waves: i32| {
        s.game.raids.world(OVERWORLD).raids[0].groups_spawned = waves;
        create_or_extend(&mut s.game, id, at);
        s.tick();
        s.tick();
        let line = "execute if entity @a[scores={raids=1}]";
        s.game.run_console_capture(line).1.contains("passed")
    };
    assert!(!triggered(&mut s, 1), "the first wave is already here");
    assert!(triggered(&mut s, 0));
}

#[test]
fn raiders_stand_on_firm_ground() {
    let (mut s, id, y) = world("raid-spots");
    let [x, _, z] = here(&s, id);
    s.tick();
    let spot = [x + 2, y, z];
    let floor = |s: &mut TestServer, block: &str| {
        let line = format!("setblock {} {} {} {block}", spot[0], y - 1, spot[2]);
        s.game.run_console_capture(&line);
        spot_ok(&s.game, spot)
    };
    assert!(floor(&mut s, "stone"));
    assert!(!floor(&mut s, "oak_leaves"));
    assert!(!floor(&mut s, "glowstone"));
    assert!(floor(&mut s, "snow[layers=1]"));
    let far = [spot[0] + 100_000, y, z];
    assert!(!spot_ok(&s.game, far), "nothing ticks there");
}
