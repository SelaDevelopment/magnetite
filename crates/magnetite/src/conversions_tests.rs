// In process checks of mob conversions in a running game.

use crate::game::test_server::TestServer;
use magnetite_block::EntityUse;
use magnetite_command::Difficulty;
use magnetite_command::rules::{Value, id as rule};
use magnetite_data::entity_data::{creeper, mushroom_cow, zombie, zombie_villager};
use magnetite_entity::GameOp;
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

// Ticks until a mob of a type shows up.
fn tick_until(s: &mut TestServer, kind: &str, max: u32) -> Option<u32> {
    (1..=max).find(|_| {
        s.tick();
        s.drain();
        find(s, kind).is_some()
    })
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
fn a_soaked_husk_turns_into_a_zombie() {
    let (mut s, at) = world("conv-husk");
    let pos = shaft(&mut s, at, "water");
    let h = summon(
        &mut s,
        "minecraft:husk",
        pos,
        &[
            ("InWaterTime", Tag::Int(600)),
            ("DrownedConversionTime", Tag::Int(5)),
        ],
    );
    assert!(tick_until(&mut s, "minecraft:zombie", 20).is_some());
    assert!(s.game.entities.get(h).is_none());
    assert!(find(&mut s, "minecraft:drowned").is_none());
}

fn villager_nbt() -> Vec<(&'static str, Tag)> {
    let mut data = Compound::new();
    data.insert("profession".into(), Tag::from("minecraft:farmer"));
    data.insert("level".into(), Tag::Int(3));
    data.insert("type".into(), Tag::from("minecraft:desert"));
    vec![("VillagerData", Tag::Compound(data)), ("Xp", Tag::Int(42))]
}

#[test]
fn a_zombie_infects_a_villager_on_hard_but_not_on_easy() {
    let (mut s, at) = world("conv-infect");
    let pos = center(at);
    let v = summon(&mut s, "minecraft:villager", pos, &villager_nbt());
    let z = summon(
        &mut s,
        "minecraft:zombie",
        [pos[0] + 1.0, pos[1], pos[2]],
        &[],
    );
    set_difficulty(&mut s, Difficulty::Hard);
    s.game.game_op(GameOp::Melee {
        attacker: z,
        target: v,
        damage: 100.0,
    });
    assert!(s.game.entities.get(v).is_none(), "the villager is gone");
    let zv = find(&mut s, "minecraft:zombie_villager").expect("zombie villager");
    let e = s.game.entities.get(zv).expect("zombie villager");
    let Some(MetaValue::VillagerData(d)) = e.meta.get(zombie_villager::DATA_VILLAGER_DATA.index)
    else {
        panic!("no villager data");
    };
    let profession = magnetite_data::registries::VILLAGER_PROFESSION.name(d.profession as u32);
    assert_eq!((profession, d.level), (Some("minecraft:farmer"), 3));
    let saved = magnetite_entity::nbt::entity_to_nbt(e).expect("saved");
    assert_eq!(saved.get("Xp").and_then(Tag::as_i64), Some(42));
    assert!(tagged(&mut s, zv));
    // On easy the villager just dies.
    let v = summon(&mut s, "minecraft:villager", pos, &villager_nbt());
    set_difficulty(&mut s, Difficulty::Easy);
    s.game.game_op(GameOp::Melee {
        attacker: z,
        target: v,
        damage: 100.0,
    });
    assert!(s.game.entities.get(v).is_some_and(|e| !e.is_alive()));
    assert_eq!(all(&mut s, "minecraft:zombie_villager").len(), 1);
}

#[test]
fn a_cured_zombie_villager_turns_back() {
    let (mut s, at) = world("conv-cure");
    let zv = summon(
        &mut s,
        "minecraft:zombie_villager",
        center(at),
        &[("ConversionTime", Tag::Int(2))],
    );
    assert!(tick_until(&mut s, "minecraft:villager", 20).is_some());
    assert!(s.game.entities.get(zv).is_none());
    let v = find(&mut s, "minecraft:villager").expect("villager");
    assert!(tagged(&mut s, v));
}

#[test]
fn piglins_and_hoglins_zombify_in_the_overworld() {
    let (mut s, at) = world("conv-piglin");
    let time = [("TimeInOverworld", Tag::Int(295))];
    let p = summon(&mut s, "minecraft:piglin", center(at), &time);
    let pos = center([at[0], at[1], at[2] + 3]);
    let b = summon(&mut s, "minecraft:piglin_brute", pos, &time);
    let pos = center([at[0], at[1], at[2] - 3]);
    let h = summon(&mut s, "minecraft:hoglin", pos, &time);
    for _ in 0..10 {
        s.tick();
    }
    s.drain();
    for id in [p, b, h] {
        assert!(s.game.entities.get(id).is_none(), "{id} converted");
    }
    let zombified = all(&mut s, "minecraft:zombified_piglin");
    assert_eq!(zombified.len(), 2);
    let zoglin = find(&mut s, "minecraft:zoglin").expect("zoglin");
    for id in zombified.into_iter().chain([zoglin]) {
        let e = s.game.entities.get(id).expect("mob");
        assert!(e.has_mob_effect("minecraft:nausea"));
    }
}

#[test]
fn a_sheared_mooshroom_turns_into_a_cow() {
    let (mut s, at) = world("conv-shear");
    let m = summon(&mut s, "minecraft:mooshroom", center(at), &[]);
    let shears = ItemStack::new(
        magnetite_data::registries::ITEM.id("shears").expect("item") as i32,
        1,
    );
    // The flat world may have cows of its own.
    let before = all(&mut s, "minecraft:cow");
    dispenser_shears(&mut s, m, &shears);
    assert!(s.game.entities.get(m).is_none());
    let cows = all(&mut s, "minecraft:cow");
    let cow = *cows.iter().find(|c| !before.contains(c)).expect("cow");
    assert!(tagged(&mut s, cow));
    assert_eq!(items(&mut s, "red_mushroom"), 5);
}

#[test]
fn a_tadpole_grows_into_a_frog() {
    let (mut s, at) = world("conv-tadpole");
    let pos = shaft(&mut s, at, "water");
    let t = summon(
        &mut s,
        "minecraft:tadpole",
        pos,
        &[("Age", Tag::Int(23995))],
    );
    assert!(tick_until(&mut s, "minecraft:frog", 20).is_some());
    assert!(s.game.entities.get(t).is_none());
    let f = find(&mut s, "minecraft:frog").expect("frog");
    assert!(
        s.game
            .entities
            .get(f)
            .and_then(|e| e.mob())
            .is_some_and(|m| m.x.persistent)
    );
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

#[test]
fn a_skeleton_in_powder_snow_turns_into_a_stray() {
    let (mut s, at) = world("conv-stray");
    let pos = shaft(&mut s, at, "powder_snow");
    let k = summon(&mut s, "minecraft:skeleton", pos, &[]);
    let t = tick_until(&mut s, "minecraft:stray", 600).expect("it froze");
    // One hundred and forty ticks in the snow.
    assert!((438..=444).contains(&t), "froze at {t}");
    assert!(s.game.entities.get(k).is_none());
}

#[test]
fn lightning_turns_pigs_and_villagers_and_changes_mooshrooms_and_creepers() {
    let (mut s, at) = world("conv-lightning");
    let p = center(at);
    let pig = summon(&mut s, "minecraft:pig", p, &[]);
    let villager = summon(&mut s, "minecraft:villager", [p[0] + 1.0, p[1], p[2]], &[]);
    let cow = summon(&mut s, "minecraft:mooshroom", [p[0], p[1], p[2] + 1.0], &[]);
    let creeper = summon(
        &mut s,
        "minecraft:creeper",
        [p[0] + 1.0, p[1], p[2] + 1.0],
        &[],
    );
    set_difficulty(&mut s, Difficulty::Normal);
    s.game.summon("minecraft:lightning_bolt", p).expect("bolt");
    for _ in 0..3 {
        s.tick();
    }
    s.drain();
    assert!(s.game.entities.get(pig).is_none() && s.game.entities.get(villager).is_none());
    let zp = find(&mut s, "minecraft:zombified_piglin").expect("zombified piglin");
    assert!(find(&mut s, "minecraft:witch").is_some());
    let e = s.game.entities.get(zp).expect("zombified piglin");
    assert!(e.mob().is_some_and(|m| m.x.persistent));
    let gold = e.equipment(magnetite_entity::mob::equip::MAINHAND);
    assert!(gold.item > 0, "it holds a golden weapon");
    let m = s.game.entities.get(cow).expect("mooshroom");
    assert_eq!(
        m.meta.get(mushroom_cow::DATA_TYPE.index),
        Some(&MetaValue::Int(1))
    );
    // Lightning does not hurt a mooshroom.
    assert!(
        m.mob().is_some_and(|m| m.health > m.max_health - 4.0),
        "unhurt"
    );
    let c = s.game.entities.get(creeper).expect("creeper");
    assert_eq!(
        c.meta.get(creeper::DATA_IS_POWERED.index),
        Some(&MetaValue::Boolean(true))
    );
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
fn a_stopped_zap_spares_the_pig_and_hurts_the_villager() {
    let (mut s, at) = world("conv-zap");
    let p = center(at);
    let pig = summon(&mut s, "minecraft:pig", p, &[]);
    let villager = summon(&mut s, "minecraft:villager", [p[0] + 1.0, p[1], p[2]], &[]);
    set_difficulty(&mut s, Difficulty::Normal);
    fake::listen();
    fake::answer(ids::ZAP, vec![CANCELLED]);
    fake::fired();
    s.game.summon("minecraft:lightning_bolt", p).expect("bolt");
    let mut zaps = 0;
    for _ in 0..3 {
        s.tick();
        let fired = fake::fired();
        zaps += fired.iter().filter(|(k, _)| *k == ids::ZAP).count();
    }
    fake::clear_answers();
    assert!(zaps >= 2, "{zaps} zaps");
    let health = |s: &mut TestServer, id: i32| {
        let m = s
            .game
            .entities
            .get(id)
            .and_then(|e| e.mob())
            .expect("it stays");
        m.health - m.max_health
    };
    assert!(health(&mut s, pig) > -4.0, "only the fire burns it");
    assert!(health(&mut s, villager) <= -4.0);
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

#[test]
fn a_cured_villager_keeps_the_helmet_that_binds_it() {
    let (mut s, at) = world("conv-cursed");
    let [x, y, z] = center(at);
    s.game.run_console_capture(&format!(
        "summon zombie_villager {x} {y} {z} {{ConversionTime:2,drop_chances:{{head:2.0f,feet:2.0f}},\
         equipment:{{head:{{id:iron_helmet,count:1,components:{{enchantments:{{binding_curse:1}}}}}},\
         feet:{{id:iron_boots,count:1}}}}}}"
    ));
    assert!(tick_until(&mut s, "minecraft:villager", 20).is_some());
    let v = find(&mut s, "minecraft:villager").expect("a villager");
    let kept = s.game.entities.get(v).and_then(|e| e.slot_item(303));
    let helmet = magnetite_data::registries::ITEM.id("iron_helmet");
    assert_eq!(kept.map(|i| i.item as u32), helmet);
    assert_eq!(items(&mut s, "minecraft:iron_helmet"), 0);
}
