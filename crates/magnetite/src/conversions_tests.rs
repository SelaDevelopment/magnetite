// In process checks of mob conversions in a running game.

use crate::game::test_server::TestServer;
use magnetite_block::EntityUse;
use magnetite_command::Difficulty;
use magnetite_command::rules::{Value, id as rule};
use magnetite_data::entity_data::zombie;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).expect("block")
}

// Shears a mob like a dispenser.
fn dispenser_shears(s: &mut TestServer, id: i32, shears: &ItemStack) {
    let e = s.game.entities.get(id).expect("mob");
    let drops = crate::dispense_entity::shear_drops(e, shears, &mut magnetite_entity::Rng::new(3));
    s.game
        .dispense_on_entity(&crate::dispense_entity::EntityAct {
            id,
            at: [0; 3],
            how: EntityUse::Shear,
            item: shears.clone(),
            drops,
        });
}

fn set_difficulty(s: &mut TestServer, d: Difficulty) {
    s.game.world.difficulty = d;
    crate::survival::rules::set_difficulty(d as u8);
}

// A flat world on hard with one player at spawn and a block eight blocks east of it.
fn world(name: &str) -> (TestServer, [i32; 3]) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    s.drain();
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(false));
    set_difficulty(&mut s, Difficulty::Hard);
    let sp = s.game.spawn;
    let at = [
        sp[0].floor() as i32 + 8,
        sp[1].floor() as i32,
        sp[2].floor() as i32,
    ];
    (s, at)
}

fn center(at: [i32; 3]) -> [f64; 3] {
    [
        f64::from(at[0]) + 0.5,
        f64::from(at[1]),
        f64::from(at[2]) + 0.5,
    ]
}

// A one block shaft three deep under a stone lid.
fn shaft(s: &mut TestServer, at: [i32; 3], fill: &str) -> [f64; 3] {
    let (fill, stone) = (state(fill), state("stone"));
    s.game.with_level(|l| {
        for dy in 1..=3 {
            magnetite_block::set_block(l, [at[0], at[1] - dy, at[2]], fill, 2);
        }
        magnetite_block::set_block(l, at, stone, 2);
    });
    center([at[0], at[1] - 3, at[2]])
}

// Live entities of a type.
fn all(s: &mut TestServer, kind: &str) -> Vec<i32> {
    let ents = &mut s.game.entities;
    ents.ids()
        .into_iter()
        .filter(|&id| {
            ents.get(id)
                .is_some_and(|e| e.kind.name == kind && !e.removed && e.is_alive())
        })
        .collect()
}

fn find(s: &mut TestServer, kind: &str) -> Option<i32> {
    all(s, kind).first().copied()
}

fn summon(s: &mut TestServer, kind: &str, pos: [f64; 3], nbt: &[(&str, Tag)]) -> i32 {
    let mut tag = Compound::new();
    for (k, v) in nbt {
        tag.insert((*k).into(), v.clone());
    }
    tag.insert("Tags".into(), Tag::List(vec![Tag::from("marked")]));
    s.game.cmd_summon_with(kind, pos, &tag).expect("summoned")
}

fn tagged(s: &mut TestServer, id: i32) -> bool {
    let Some(u) = s.game.entities.get(id).map(|e| e.uuid) else {
        return false;
    };
    s.game.world.cmd.tags_of(&u).iter().any(|t| t == "marked")
}

fn items(s: &mut TestServer, item: &str) -> i32 {
    let want = magnetite_data::registries::ITEM.id(item).expect("item") as i32;
    let ents = &mut s.game.entities;
    ents.ids()
        .into_iter()
        .filter_map(|id| {
            let e = ents.get(id)?;
            let i = e.item().filter(|i| !e.removed && i.stack.item == want)?;
            Some(i.stack.count)
        })
        .sum()
}

#[test]
fn a_zombie_under_water_turns_into_a_drowned() {
    let (mut s, at) = world("conv-drown");
    let pos = shaft(&mut s, at, "water");
    let z = summon(&mut s, "minecraft:zombie", pos, &[]);
    let mut shook = None;
    let mut turned = None;
    for t in 1..=1000 {
        s.tick();
        s.drain();
        let shaking = s.game.entities.get(z).is_some_and(|e| {
            e.meta.get(zombie::DATA_DROWNED_CONVERSION_ID.index) == Some(&MetaValue::Boolean(true))
        });
        if shaking && shook.is_none() {
            shook = Some(t);
        }
        if find(&mut s, "minecraft:drowned").is_some() {
            turned = Some(t);
            break;
        }
    }
    let (shook, turned) = (shook.expect("it shook"), turned.expect("it drowned"));
    // Six hundred ticks under water.
    assert!((598..=603).contains(&shook), "shook at {shook}");
    assert_eq!(turned - shook, 301);
    assert!(s.game.entities.get(z).is_none(), "the zombie is gone");
    let d = find(&mut s, "minecraft:drowned").expect("drowned");
    assert!(tagged(&mut s, d), "the tags moved over");
}

#[test]
fn a_mob_summoned_with_data_gets_no_gear() {
    let (mut s, at) = world("conv-no-gear");
    let k = summon(&mut s, "minecraft:skeleton", center(at), &[]);
    let gear = |s: &mut TestServer, id| {
        let e = s.game.entities.get(id).expect("skeleton");
        (0..6).filter(|&i| !e.equipment(i).is_empty()).count()
    };
    assert_eq!(gear(&mut s, k), 0);
    let plain = s.game.summon("minecraft:skeleton", center(at));
    assert!(gear(&mut s, plain.expect("summoned")) > 0);
}

// The transform events fired on this thread since the last look.
fn transforms() -> Vec<Vec<u8>> {
    fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::TRANSFORM)
        .map(|(_, p)| p)
        .collect()
}

#[test]
fn a_cancelled_transform_keeps_the_zombie_and_starts_over() {
    let (mut s, at) = world("conv-cancel");
    let pos = shaft(&mut s, at, "water");
    let z = summon(
        &mut s,
        "minecraft:zombie",
        pos,
        &[
            ("InWaterTime", Tag::Int(600)),
            ("DrownedConversionTime", Tag::Int(3)),
        ],
    );
    fake::listen();
    fake::answer(ids::TRANSFORM, vec![CANCELLED]);
    transforms();
    let fired = (0..20).find_map(|_| {
        s.tick();
        transforms().into_iter().next()
    });
    let payload = fired.expect("the transform event fired");
    let mut a = fake::read(&payload);
    assert_eq!(a.int(), Some(0), "a conversion");
    assert_eq!(a.int(), Some(z));
    assert_eq!(a.str().as_deref(), Some("minecraft:zombie"));
    for _ in 0..3 {
        a.double();
    }
    assert_eq!(a.str().as_deref(), Some("DROWNED"));
    assert_eq!(a.int(), Some(1));
    assert_eq!(a.int(), Some(-1));
    assert_eq!(a.str().as_deref(), Some("minecraft:drowned"));
    // The zombie stays.
    let e = s.game.entities.get(z).expect("the zombie stays");
    assert_eq!(
        e.meta.get(zombie::DATA_DROWNED_CONVERSION_ID.index),
        Some(&MetaValue::Boolean(false))
    );
    let saved = magnetite_entity::nbt::entity_to_nbt(e).expect("saved");
    assert_eq!(
        saved.get("DrownedConversionTime").and_then(Tag::as_i64),
        Some(-1)
    );
    for _ in 0..200 {
        s.tick();
    }
    s.drain();
    assert!(transforms().is_empty(), "no event every tick");
    assert!(find(&mut s, "minecraft:drowned").is_none());
    assert!(s.game.entities.get(z).is_some());
    // A cancelled shear keeps the mooshroom and drops nothing.
    let m = summon(&mut s, "minecraft:mooshroom", center(at), &[]);
    let shears = ItemStack::new(
        magnetite_data::registries::ITEM.id("shears").expect("item") as i32,
        1,
    );
    dispenser_shears(&mut s, m, &shears);
    assert_eq!(transforms().len(), 1);
    assert!(s.game.entities.get(m).is_some());
    assert_eq!(items(&mut s, "red_mushroom"), 0);
    fake::clear_answers();
}

#[test]
fn summoned_data_brings_its_riders() {
    let (mut s, _, y) = crate::mob_world::tests::world("summon-riders");
    let at = format!("6.5 {y} 6.5");
    let uuid = "UUID:[I;1,2,3,4]";
    let line = format!(
        "summon minecraft:axolotl {at} {{{uuid},Passengers:[{{id:\"minecraft:axolotl\",Tags:[\"top\"]}}]}}"
    );
    assert_eq!(s.game.run_console_capture(&line).0, 1);
    let top = s
        .game
        .run_console_capture("execute as @e[tag=top] on vehicle if entity @s");
    assert_eq!(top.0, 1, "{}", top.1);
    // The same uuid comes only once.
    let again = s
        .game
        .run_console_capture(&format!("summon minecraft:axolotl {at} {{{uuid}}}"));
    assert!(again.1.contains("duplicate UUIDs"), "{}", again.1);
    assert_eq!(all(&mut s, "minecraft:axolotl").len(), 2);
}
