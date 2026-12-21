// Plugin events of blocks that react to power or to a touch.

use super::testlevel::TestLevel;
use crate::level::{Dir, EntityRef, Level, Pos};
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_world::BlockEntity;

const AT: Pos = [0, 1, 0];

fn world() -> TestLevel {
    fake::listen();
    fake::clear_answers();
    fake::fired();
    let mut l = TestLevel::new();
    l.floor(-6..=6, -6..=6);
    l
}

fn cow(id: i32) -> EntityRef {
    EntityRef {
        id,
        kind: "minecraft:cow".into(),
        pos: [0.5, 1.0, 0.5],
        living: true,
        spectator: false,
        ignores_triggers: false,
        on_ground: true,
    }
}

// Name, properties and the property that power changes.
type Part = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static str,
);

// Old and new power of the events of one block.
fn currents(at: Pos) -> Vec<(i32, i32)> {
    fake::fired()
        .iter()
        .filter(|(k, _)| *k == ids::BLOCK_REDSTONE)
        .filter_map(|(_, p)| {
            let mut r = fake::read(p);
            let pos = [r.int()?, r.int()?, r.int()?];
            (pos == at).then_some((r.int()?, r.int()?))
        })
        .collect()
}

// Ids of the entities that touched something.
fn touched() -> Vec<i32> {
    fake::fired()
        .iter()
        .filter(|(k, _)| *k == ids::PHYSICAL)
        .filter_map(|(_, p)| fake::read(p).int())
        .collect()
}

fn power_is(value: i32) {
    fake::answer_with(ids::BLOCK_REDSTONE, 0, |p| {
        p.int(value);
    });
}

// Powers a part from the side and returns a property of it.
fn powered(
    l: &mut TestLevel,
    name: &str,
    props: &[(&str, &str)],
    key: &str,
) -> Option<&'static str> {
    l.put(AT, name, props);
    l.put([-1, 1, 0], "redstone_block", &[]);
    l.run(6);
    l.prop(AT, key)
}

#[test]
fn powered_parts_tell_plugins_and_obey_them() {
    let parts: &[Part] = &[
        ("redstone_wire", &[], "power"),
        ("redstone_lamp", &[], "lit"),
        ("repeater", &[("facing", "west")], "powered"),
        ("comparator", &[("facing", "west")], "powered"),
        ("powered_rail", &[("shape", "north_south")], "powered"),
        ("iron_trapdoor", &[], "powered"),
        ("oak_fence_gate", &[], "powered"),
        ("note_block", &[], "powered"),
        ("bell", &[], "powered"),
        ("copper_bulb", &[], "powered"),
        ("oak_shelf", &[], "powered"),
        ("skeleton_skull", &[], "powered"),
    ];
    for (name, props, key) in parts {
        let mut l = world();
        let before = {
            l.put(AT, name, props);
            l.prop(AT, key)
        };
        power_is(0);
        let after = powered(&mut l, name, props, key);
        assert_eq!(after, before, "{name} turned on against a plugin");
        assert!(currents(AT).contains(&(0, 15)), "{name} told nobody");
        fake::clear_answers();
        let mut l = world();
        let after = powered(&mut l, name, props, key);
        assert_ne!(after, before, "{name} stayed off");
        assert_eq!(currents(AT), vec![(0, 15)], "{name}");
        l.put([-1, 1, 0], "air", &[]);
        l.run(6);
        assert_eq!(l.prop(AT, key), before, "{name} stayed on");
        assert_eq!(currents(AT), vec![(15, 0)], "{name}");
    }
}

#[test]
fn pulses_tell_plugins_and_obey_them() {
    type Pulse = fn(&mut TestLevel);
    let hit: Pulse = |l| {
        let s = l.block(AT);
        let shot = crate::Shot::of("minecraft:arrow");
        let middle = [0.5, 1.5, 0.0];
        crate::behaviour(s).projectile_hit(l, s, AT, middle, Dir::North, &shot);
    };
    let parts: [(&str, &str, &str, Pulse); 3] = [
        ("target", "power", "0", hit),
        ("lightning_rod", "powered", "false", |l| {
            super::lightning_rod_struck(l, AT);
        }),
        ("lectern", "powered", "false", |l| {
            crate::blocks::lectern_turned(l, AT);
        }),
    ];
    for (name, key, off, pulse) in parts {
        let mut l = world();
        l.put(AT, name, &[]);
        power_is(0);
        pulse(&mut l);
        assert_eq!(l.prop(AT, key), Some(off), "{name} turned on");
        assert_eq!(currents(AT), vec![(0, 15)], "{name}");
        fake::clear_answers();
        l.run(25);
        fake::fired();
        pulse(&mut l);
        assert_ne!(l.prop(AT, key), Some(off), "{name} stayed off");
        l.run(25);
        assert_eq!(l.prop(AT, key), Some(off), "{name} stayed on");
        assert_eq!(currents(AT), vec![(0, 15), (15, 0)], "{name}");
        // A plugin may keep the signal up.
        pulse(&mut l);
        power_is(15);
        l.run(25);
        assert_ne!(l.prop(AT, key), Some(off), "{name} turned off");
        fake::clear_answers();
        fake::fired();
    }
}

#[test]
fn a_command_block_only_wakes_when_plugins_let_it() {
    for allowed in [false, true] {
        let mut l = world();
        l.put(AT, "command_block", &[]);
        let s = l.block(AT);
        let mut be = BlockEntity::new("minecraft:command_block");
        be.data = crate::blocks::fresh_command_data(s);
        l.set_block_entity(AT, be);
        power_is(if allowed { 15 } else { 0 });
        l.put([-1, 1, 0], "redstone_block", &[]);
        fake::clear_answers();
        let powered = crate::blocks::command_flags(&l, AT).unwrap().0;
        assert_eq!(powered, allowed);
        assert_eq!(currents(AT), vec![(0, 15)]);
    }
}

#[test]
fn a_plugin_picks_the_power_of_dust() {
    let mut l = world();
    power_is(7);
    let after = powered(&mut l, "redstone_wire", &[], "power");
    fake::clear_answers();
    assert_eq!(after, Some("7"));
}

#[test]
fn levers_and_torches_stay_when_a_plugin_keeps_their_power() {
    let mut l = world();
    l.put(AT, "lever", &[("face", "floor"), ("facing", "north")]);
    power_is(0);
    let s = l.block(AT);
    super::pull_lever(&mut l, s, AT);
    assert_eq!(l.prop(AT, "powered"), Some("false"));
    fake::clear_answers();
    super::pull_lever(&mut l, s, AT);
    assert_eq!(l.prop(AT, "powered"), Some("true"));
    assert_eq!(currents(AT), vec![(0, 15), (0, 15)]);

    let mut l = world();
    l.put(AT, "stone", &[]);
    l.put([0, 2, 0], "redstone_torch", &[]);
    power_is(15);
    l.put(AT, "redstone_block", &[]);
    l.run(6);
    fake::clear_answers();
    assert_eq!(l.prop([0, 2, 0], "lit"), Some("true"));
    assert!(currents([0, 2, 0]).contains(&(15, 0)));
}

#[test]
fn a_plate_asks_for_each_entity_until_one_may_press_it() {
    let mut l = world();
    l.put(AT, "oak_pressure_plate", &[]);
    l.mobs = vec![cow(1), cow(2)];
    let press = |l: &mut TestLevel| {
        let s = l.block(AT);
        crate::behaviour(s).entity_inside(l, s, AT, &cow(1));
    };
    fake::answer(ids::PHYSICAL, vec![CANCELLED]);
    press(&mut l);
    assert_eq!(l.prop(AT, "powered"), Some("false"));
    assert_eq!(touched(), vec![1, 2]);

    fake::clear_answers();
    press(&mut l);
    assert_eq!(l.prop(AT, "powered"), Some("true"));
    assert_eq!(touched(), vec![1]);
    l.run(25);
    assert_eq!(l.prop(AT, "powered"), Some("true"));
    assert!(touched().is_empty(), "a pressed plate does not ask again");
    l.mobs.clear();
    l.run(25);
    assert_eq!(l.prop(AT, "powered"), Some("false"));
    assert_eq!(currents(AT), vec![(15, 0)]);
}

#[test]
fn a_weighted_plate_only_counts_who_may_press_it() {
    let mut l = world();
    l.put(AT, "light_weighted_pressure_plate", &[]);
    l.mobs = vec![cow(1), cow(2), cow(3)];
    let s = l.block(AT);
    crate::behaviour(s).entity_inside(&mut l, s, AT, &cow(1));
    assert_eq!(l.int(AT, "power"), 3);
    assert_eq!(touched(), vec![1, 2, 3]);
    fake::answer(ids::PHYSICAL, vec![CANCELLED]);
    l.run(25);
    fake::clear_answers();
    assert_eq!(l.int(AT, "power"), 0);
}

#[test]
fn ore_only_glows_under_who_may_touch_it() {
    let mut l = world();
    l.put(AT, "redstone_ore", &[]);
    fake::answer(ids::PHYSICAL, vec![CANCELLED]);
    super::step_on_ore(&mut l, AT, &cow(4));
    assert_eq!(l.prop(AT, "lit"), Some("false"));
    assert_eq!(touched(), vec![4]);
    fake::clear_answers();
    super::step_on_ore(&mut l, AT, &cow(4));
    assert_eq!(l.prop(AT, "lit"), Some("true"));
}

#[test]
fn eggs_break_under_feet_one_by_one() {
    let mut l = world();
    l.put(AT, "turtle_egg", &[("eggs", "2")]);
    fake::answer(ids::PHYSICAL, vec![CANCELLED]);
    crate::ticking::tread_on_eggs(&mut l, AT, &cow(5), 1);
    assert_eq!(l.prop(AT, "eggs"), Some("2"));
    assert_eq!(touched(), vec![5]);
    fake::clear_answers();
    crate::ticking::tread_on_eggs(&mut l, AT, &cow(5), 1);
    assert_eq!(l.prop(AT, "eggs"), Some("1"));
    crate::ticking::tread_on_eggs(&mut l, AT, &cow(5), 1);
    assert_eq!(l.name(AT), "minecraft:air");
    assert!(l.sounds.iter().any(|s| s.contains("turtle.egg_break")));
}

#[test]
fn a_dripleaf_gives_way_under_an_entity() {
    let mut l = world();
    l.put(AT, "big_dripleaf", &[]);
    let mut e = cow(6);
    e.pos = [0.5, 1.9375, 0.5];
    let stand = |l: &mut TestLevel, e: &EntityRef| {
        let s = l.block(AT);
        crate::behaviour(s).entity_inside(l, s, AT, e);
    };
    fake::answer(ids::PHYSICAL, vec![CANCELLED]);
    stand(&mut l, &e);
    assert_eq!(l.prop(AT, "tilt"), Some("none"));
    fake::clear_answers();
    e.pos[1] = 1.5;
    stand(&mut l, &e);
    assert_eq!(
        l.prop(AT, "tilt"),
        Some("none"),
        "the entity is below the leaf"
    );
    e.pos[1] = 1.9375;
    e.on_ground = false;
    stand(&mut l, &e);
    assert_eq!(l.prop(AT, "tilt"), Some("none"), "the entity flies");
    e.on_ground = true;
    stand(&mut l, &e);
    assert_eq!(l.prop(AT, "tilt"), Some("unstable"));
    l.run(40);
    assert_eq!(l.prop(AT, "tilt"), Some("full"));
}

#[test]
fn a_shot_at_a_bell_counts_for_its_player() {
    let at = [0, 1, 0];
    let mut l = TestLevel::default();
    let bell = crate::state::default_of("minecraft:bell");
    l.write(at, bell);
    l.players.push(7);
    let shot = crate::behaviour::Shot {
        owner: Some((7, 70)),
        ..crate::behaviour::Shot::of("minecraft:arrow")
    };
    let side = [0.5, 1.5, 0.0];
    let b = crate::behaviour(bell);
    // The bell only rings from its open sides.
    for face in [Dir::East, Dir::North] {
        l.stats.clear();
        b.projectile_hit(&mut l, bell, at, side, face, &shot);
        let rung = l.sounds.iter().any(|s| s == "minecraft:block.bell.use");
        assert_eq!(!l.stats.is_empty(), rung, "{face:?}");
    }
    assert_eq!(l.stats, [(7, "minecraft:bell_ring")]);

    // A mob rings it as well and counts nothing.
    let shot = crate::behaviour::Shot {
        owner: Some((8, 80)),
        ..shot
    };
    l.sounds.clear();
    b.projectile_hit(&mut l, bell, at, side, Dir::North, &shot);
    assert!(l.sounds.iter().any(|s| s == "minecraft:block.bell.use"));
    assert_eq!(l.stats.len(), 1);
}
