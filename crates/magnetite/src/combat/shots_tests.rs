// What enchantments do to shots and to blocks they hit.

use crate::combat::tests::{mob, world};
use crate::game::test_server::TestServer;
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::{Effect, Pickup, Rng, Vec3, shoot_arrow};
use magnetite_protocol::types::ItemStack;

// Sends a projectile down from a point the way a shot goes.
fn drop_shot(
    s: &mut TestServer,
    name: &str,
    at: Vec3,
    owner: Option<i32>,
    (weapon, ammo): (&ItemStack, Option<&ItemStack>),
) -> i32 {
    let id = s.game.entities.reserve_id();
    let mut e = shoot_arrow(
        id,
        name,
        at,
        Vec3::new(0.0, -1.0, 0.0),
        1.5,
        0.0,
        owner,
        owner.is_some(),
        Pickup::Yes,
        false,
        Rng::new(4),
    );
    e.shot_from(weapon, ammo);
    s.game.apply_effects(vec![Effect::Spawn(Box::new(e))]);
    id
}

fn bolts(s: &TestServer) -> Vec<i32> {
    let all = s.game.entities.ids();
    let bolt = |id: &i32| {
        let e = s.game.ent(*id);
        e.is_some_and(|e| e.kind.name == "minecraft:lightning_bolt")
    };
    all.into_iter().filter(bolt).collect()
}

fn storm(s: &mut TestServer, on: bool) {
    let weather = if on { "thunder" } else { "clear" };
    s.game.run_console_capture(&format!("weather {weather}"));
    let data = &mut s.game.world.weather;
    data.thunder_level = if on { 1.0 } else { 0.0 };
    data.rain_level = data.thunder_level;
}

// Counts the bolts after a trident with channeling came down on a cow.
fn struck(name: &str, thunder: bool, roof: bool) -> (Vec<(i32, Option<i32>)>, i32) {
    let (mut s, ids, y) = world(name, 1);
    storm(&mut s, thunder);
    mob(&mut s, "minecraft:cow", Vec3::new(8.5, y, 8.5));
    if roof {
        let top = y as i32 + 6;
        let line = format!("fill 4 {top} 4 12 {top} 12 minecraft:stone");
        s.game.run_console_capture(&line);
    }
    let trident = enchanted_stack("trident", &[("channeling", 1)]);
    let at = Vec3::new(8.5, y + 4.0, 8.5);
    let player = ids[0];
    drop_shot(
        &mut s,
        "minecraft:trident",
        at,
        Some(player),
        (&trident, None),
    );
    let mut seen = Vec::new();
    for _ in 0..5 {
        s.tick();
        for id in bolts(&s) {
            let caller = s.game.ent(id).and_then(|e| e.thing()).map(|t| t.owner);
            seen.push((id, caller.flatten()));
        }
    }
    seen.sort_unstable();
    seen.dedup();
    (seen, player)
}

#[test]
fn channeling_calls_lightning_only_in_a_storm_under_the_sky() {
    let (seen, player) = struck("shots-storm", true, false);
    let callers: Vec<_> = seen.iter().map(|s| s.1).collect();
    assert_eq!(callers, [Some(player)]);
    assert!(struck("shots-calm", false, false).0.is_empty());
    assert!(struck("shots-roof", true, true).0.is_empty());
}

#[test]
fn a_channeling_trident_on_a_rod_calls_lightning() {
    let (mut s, ids, y) = world("shots-rod", 1);
    storm(&mut s, true);
    let ground = y as i32;
    let trident = enchanted_stack("trident", &[("channeling", 1)]);
    let mut at = |x: i32, block: &str| {
        let line = format!("setblock {x} {ground} 8 minecraft:{block}");
        s.game.run_console_capture(&line);
        let from = Vec3::new(f64::from(x) + 0.5, y + 3.0, 8.5);
        drop_shot(
            &mut s,
            "minecraft:trident",
            from,
            Some(ids[0]),
            (&trident, None),
        );
        let mut seen = 0;
        for _ in 0..6 {
            s.tick();
            seen = seen.max(bolts(&s).len());
        }
        for _ in 0..30 {
            s.tick();
        }
        seen
    };
    assert_eq!(at(8, "stone"), 0);
    assert_eq!(at(11, "lightning_rod"), 1);
}

#[test]
fn a_flame_bow_lights_its_arrows_and_a_plain_one_does_not() {
    let (mut s, _, y) = world("shots-flame", 1);
    let arrow = enchanted_stack("arrow", &[]);
    for (enchants, burns) in [(&[("flame", 1)][..], true), (&[][..], false)] {
        let bow = enchanted_stack("bow", enchants);
        let at = Vec3::new(8.5, y + 9.0, 8.5);
        let id = drop_shot(&mut s, "minecraft:arrow", at, None, (&bow, Some(&arrow)));
        let e = s.game.ent(id).expect("arrow");
        assert_eq!(e.projectile_burning(), burns);
        assert_eq!(e.burn_ticks(), Some(if burns { 2000 } else { 0 }));
    }
}

#[test]
fn a_loyal_trident_shows_its_shine_and_loyalty() {
    use magnetite_data::entity_data::thrown_trident::{ID_FOIL, ID_LOYALTY};
    use magnetite_protocol::types::MetaValue;
    let (mut s, _, y) = world("shots-loyal", 1);
    let trident = enchanted_stack("trident", &[("loyalty", 2)]);
    let at = Vec3::new(8.5, y + 9.0, 8.5);
    let id = drop_shot(&mut s, "minecraft:trident", at, None, (&trident, None));
    let e = s.game.ent(id).expect("trident");
    assert_eq!(e.meta.get(ID_FOIL.index), Some(&MetaValue::Boolean(true)));
    assert_eq!(e.meta.get(ID_LOYALTY.index), Some(&MetaValue::Byte(2)));
}
