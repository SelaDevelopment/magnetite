// Mob spawner blocks and spawner minecarts on a small flat world.

use super::*;
use crate::blocks::BlockOut;
use crate::game::test_server::TestServer;
use magnetite_world::BlockEntity;

fn world(name: &str) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(&format!("spawner-{name}"));
    for x in -4..=4 {
        for z in -4..=4 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1].floor() as i32;
    (s, pid, y)
}

fn entry(id: &str) -> Tag {
    let mut e = Compound::new();
    e.insert("id".into(), Tag::String(id.into()));
    let mut d = Compound::new();
    d.insert("entity".into(), Tag::Compound(e));
    Tag::Compound(d)
}

// A spawner block with saved data.
fn place(s: &mut TestServer, at: Pos, data: Compound) {
    let state = magnetite_data::blocks::default_state("spawner").expect("spawner");
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, state, 3);
        l.set_block_entity(
            at,
            BlockEntity {
                kind: KIND.into(),
                data,
            },
        );
    });
}

// Data of a spawner ready to try.
fn ready(id: &str) -> Compound {
    let mut d = entry(id).as_compound().cloned().unwrap_or_default();
    d.insert("custom_spawn_rules".into(), Tag::Compound(Compound::new()));
    let mut c = Compound::new();
    c.insert("SpawnData".into(), Tag::Compound(d));
    c.insert("Delay".into(), Tag::Short(0));
    c
}

// One spawner block tick the way the world stage runs it.
fn tick(s: &mut TestServer, at: Pos) {
    let info = s.game.world_info();
    let mut out = BlockOut::default();
    let mut fx = Vec::new();
    {
        let g = &mut s.game;
        let mut level =
            GameLevel::new(&mut g.chunks, info, g.tick, &mut out).with_entities(&g.entities);
        tick_block(&mut level, at, &info, &g.mob_spawn, &mut fx);
    }
    s.game.apply_block_out(out);
    s.game.apply_effects(fx);
}

fn data_at(s: &mut TestServer, at: Pos) -> Compound {
    s.game
        .with_level(|l| l.block_entity(at).map(|b| b.data.clone()))
        .expect("spawner")
}

fn count(s: &mut TestServer, kind: &str) -> usize {
    let ids = s.game.entities.ids();
    ids.into_iter()
        .filter(|&id| s.game.entities.get(id).is_some_and(|e| e.kind.name == kind))
        .count()
}

fn short(c: &Compound, k: &str) -> i64 {
    c.get(k).and_then(Tag::as_i64).unwrap_or(-999)
}

#[test]
fn saved_spawners_keep_the_vanilla_keys() {
    let mut c = Compound::new();
    c.insert("Delay".into(), Tag::Short(7));
    c.insert("MinSpawnDelay".into(), Tag::Short(10));
    c.insert("MaxSpawnDelay".into(), Tag::Short(30));
    c.insert("SpawnCount".into(), Tag::Short(2));
    c.insert("MaxNearbyEntities".into(), Tag::Short(3));
    c.insert("RequiredPlayerRange".into(), Tag::Short(9));
    c.insert("SpawnRange".into(), Tag::Short(5));
    c.insert("SpawnData".into(), entry("cow"));
    let sp = BaseSpawner::load(&c);
    assert_eq!(
        (sp.delay, sp.min_delay, sp.max_delay, sp.count),
        (7, 10, 30, 2)
    );
    assert_eq!((sp.max_nearby, sp.player_range, sp.spawn_range), (3, 9, 5));
    // Ids get their namespace.
    assert_eq!(
        sp.next_data().and_then(SpawnData::id),
        Some("minecraft:cow")
    );
    assert_eq!(sp.potentials.len(), 1);
    let mut out = Compound::new();
    sp.save(&mut out);
    for k in [
        "Delay",
        "MinSpawnDelay",
        "MaxSpawnDelay",
        "SpawnCount",
        "MaxNearbyEntities",
        "RequiredPlayerRange",
        "SpawnRange",
    ] {
        assert!(matches!(out.get(k), Some(Tag::Short(_))), "{k} is a short");
    }
    assert!(matches!(out.get("SpawnPotentials"), Some(Tag::List(l)) if l.len() == 1));
    // Saved data loads back to the same saved data.
    let mut again = Compound::new();
    BaseSpawner::load(&out).save(&mut again);
    assert_eq!(again, out);

    // A generated spawner has its entity and no potentials.
    let mut generated = Compound::new();
    generated.insert("SpawnData".into(), entry("minecraft:skeleton"));
    generated.insert("SpawnPotentials".into(), Tag::List(Vec::new()));
    let sp = BaseSpawner::load(&generated);
    assert!(sp.potentials.is_empty());
    assert_eq!(sp.delay, 20);
    assert_eq!(
        sp.next_data().and_then(SpawnData::id),
        Some("minecraft:skeleton")
    );
    // Without potentials the entry becomes the only one.
    assert_eq!(BaseSpawner::load(&c).potentials.len(), 1);
    let empty = BaseSpawner::load(&Compound::new());
    assert_eq!(empty.potentials, vec![(SpawnData::default(), 1)]);
    assert!(empty.next_data().is_none());
}

#[test]
fn broken_entries_and_light_rules_load_like_the_codecs() {
    let rules = |r: Compound| {
        let mut d = entry("zombie").as_compound().cloned().unwrap_or_default();
        d.insert("custom_spawn_rules".into(), Tag::Compound(r));
        SpawnData::from_tag(&Tag::Compound(d))
    };
    // One number is both ends.
    let mut r = Compound::new();
    r.insert("block_light_limit".into(), Tag::Int(0));
    let mut sky = Compound::new();
    sky.insert("min_inclusive".into(), Tag::Int(4));
    sky.insert("max_inclusive".into(), Tag::Int(9));
    r.insert("sky_light_limit".into(), Tag::Compound(sky));
    let d = rules(r).expect("valid rules");
    let saved = d.to_tag();
    let saved = saved
        .as_compound()
        .and_then(|c| c.get("custom_spawn_rules"));
    let mut want = Compound::new();
    want.insert("block_light_limit".into(), Tag::Int(0));
    want.insert(
        "sky_light_limit".into(),
        Tag::List(vec![Tag::Int(4), Tag::Int(9)]),
    );
    assert_eq!(saved, Some(&Tag::Compound(want)));
    // An unreadable limit allows all light.
    let mut r = Compound::new();
    r.insert("block_light_limit".into(), Tag::String("dark".into()));
    let lenient = rules(r).expect("lenient limit");
    let saved = lenient.to_tag();
    let saved = saved
        .as_compound()
        .and_then(|c| c.get("custom_spawn_rules"));
    assert_eq!(saved, Some(&Tag::Compound(Compound::new())));
    let mut r = Compound::new();
    r.insert(
        "sky_light_limit".into(),
        Tag::List(vec![Tag::Int(0), Tag::Int(16)]),
    );
    assert!(rules(r).is_none());
    // A negative weight breaks the whole list.
    let mut bad = Compound::new();
    bad.insert("data".into(), entry("cow"));
    bad.insert("weight".into(), Tag::Int(-1));
    let mut c = Compound::new();
    c.insert("SpawnData".into(), entry("pig"));
    c.insert(
        "SpawnPotentials".into(),
        Tag::List(vec![Tag::Compound(bad)]),
    );
    let sp = BaseSpawner::load(&c);
    assert_eq!(sp.potentials.len(), 1);
    assert_eq!(sp.potentials[0].0.id(), Some("minecraft:pig"));
}

#[test]
fn an_egg_changes_the_entry_in_use() {
    let mut rng = Rng::new(1);
    let mut sp = BaseSpawner::load(&ready("pig"));
    sp.set_entity_id("minecraft:cow", &mut rng);
    assert_eq!(
        sp.next_data().and_then(SpawnData::id),
        Some("minecraft:cow")
    );
    // The potential the entry came from changed with it.
    assert_eq!(sp.potentials[0].0.id(), Some("minecraft:cow"));
    let mut extra = Compound::new();
    extra.insert("NoAI".into(), Tag::Byte(1));
    sp.set_entity_data("minecraft:zombie", &extra, &mut rng);
    let next = sp.next_data().expect("entry");
    assert_eq!(next.id(), Some("minecraft:zombie"));
    assert_eq!(next.entity.get("NoAI"), Some(&Tag::Byte(1)));
}

#[test]
fn a_spawner_block_spawns_near_a_player_and_waits_again() {
    let (mut s, _, y) = world("block");
    let at = [2, y, 2];
    place(&mut s, at, ready("pig"));
    tick(&mut s, at);
    let pigs = count(&mut s, "minecraft:pig");
    assert!((1..=4).contains(&pigs), "spawned {pigs} pigs");
    let d = data_at(&mut s, at);
    let delay = short(&d, "Delay");
    assert!((200..800).contains(&delay), "new delay {delay}");
    // The delay counts down only while a player is near.
    tick(&mut s, at);
    assert_eq!(short(&data_at(&mut s, at), "Delay"), delay - 1);
    assert_eq!(count(&mut s, "minecraft:pig"), pigs);
}

#[test]
fn a_boat_in_the_way_stops_a_spawner() {
    let (mut s, _, y) = world("boat");
    let at = [2, y, 2];
    let spot = [4.5, f64::from(y), 4.5];
    let mut data = ready("pig");
    if let Some(Tag::Compound(d)) = data.get_mut("SpawnData")
        && let Some(Tag::Compound(e)) = d.get_mut("entity")
    {
        let pos = spot.iter().map(|&c| Tag::Double(c)).collect();
        e.insert("Pos".into(), Tag::List(pos));
    }
    place(&mut s, at, data);
    let boat = s.game.summon("minecraft:oak_boat", spot).expect("a boat");
    tick(&mut s, at);
    assert_eq!(count(&mut s, "minecraft:pig"), 0, "the boat is in the way");
    s.game.remove_entity(boat, magnetite_entity::Gone::Quiet);
    tick(&mut s, at);
    assert!(count(&mut s, "minecraft:pig") > 0);
}

#[test]
fn far_players_rules_and_crowds_stop_a_spawner() {
    let (mut s, _, y) = world("stops");
    let mut far = ready("pig");
    far.insert("RequiredPlayerRange".into(), Tag::Short(1));
    let at = [24, y, 24];
    place(&mut s, at, far);
    tick(&mut s, at);
    assert_eq!(short(&data_at(&mut s, at), "Delay"), 0, "nobody near");
    assert_eq!(count(&mut s, "minecraft:pig"), 0);

    // No room for more mobs ends the try with a new delay.
    let mut full = ready("pig");
    full.insert("MaxNearbyEntities".into(), Tag::Short(0));
    let at = [1, y, 1];
    place(&mut s, at, full);
    tick(&mut s, at);
    assert_eq!(count(&mut s, "minecraft:pig"), 0);
    assert!(short(&data_at(&mut s, at), "Delay") >= 200);

    // The game rule turns every spawner off.
    s.game
        .run_command(None, "gamerule spawner_blocks_work false");
    let at = [3, y, -2];
    place(&mut s, at, ready("pig"));
    tick(&mut s, at);
    assert_eq!(short(&data_at(&mut s, at), "Delay"), 0);
}

#[test]
fn light_rules_and_equipment_come_from_the_entry() {
    let (mut s, _, y) = world("rules");
    crate::survival::rules::set_difficulty(2);
    // No block light around.
    let mut dark = entry("zombie").as_compound().cloned().unwrap_or_default();
    let mut rules = Compound::new();
    rules.insert(
        "block_light_limit".into(),
        Tag::List(vec![Tag::Int(14), Tag::Int(15)]),
    );
    dark.insert("custom_spawn_rules".into(), Tag::Compound(rules));
    let mut data = ready("zombie");
    data.insert("SpawnData".into(), Tag::Compound(dark));
    let at = [2, y, -3];
    place(&mut s, at, data);
    tick(&mut s, at);
    assert_eq!(count(&mut s, "minecraft:zombie"), 0);

    let mut geared = Compound::new();
    let mut zombie = Compound::new();
    zombie.insert("id".into(), Tag::String("minecraft:zombie".into()));
    zombie.insert("PersistenceRequired".into(), Tag::Byte(1));
    geared.insert("entity".into(), Tag::Compound(zombie));
    geared.insert("custom_spawn_rules".into(), Tag::Compound(Compound::new()));
    let mut table = Compound::new();
    table.insert(
        "loot_table".into(),
        Tag::String("minecraft:equipment/trial_chamber_melee".into()),
    );
    table.insert("slot_drop_chances".into(), Tag::Float(0.0));
    geared.insert("equipment".into(), Tag::Compound(table));
    let mut data = ready("zombie");
    data.insert("SpawnData".into(), Tag::Compound(geared));
    let at = [-3, y, 2];
    place(&mut s, at, data);
    for _ in 0..3 {
        if count(&mut s, "minecraft:zombie") > 0 {
            break;
        }
        let mut d = data_at(&mut s, at);
        d.insert("Delay".into(), Tag::Short(0));
        place(&mut s, at, d);
        tick(&mut s, at);
    }
    let ids = s.game.entities.ids();
    let zombie = ids
        .into_iter()
        .find(|&id| {
            s.game
                .entities
                .get(id)
                .is_some_and(|e| e.kind.name == "minecraft:zombie")
        })
        .expect("a zombie came");
    let e = s.game.entities.get(zombie).expect("zombie");
    let armed = (0..6).any(|slot| !e.equipment(slot).is_empty());
    assert!(armed, "the equipment table dressed the zombie");
    let m = e.mob().expect("mob");
    assert!(m.x.equip.done, "entries with data get no rolled gear");
}

#[test]
fn a_spawner_minecart_shares_the_spawner() {
    let (mut s, pid, y) = world("cart");
    let p = s.game.entities.get(pid).map(|e| e.pos).expect("player");
    let cart = s
        .game
        .summon("minecraft:spawner_minecart", [p.x + 2.0, y as f64, p.z])
        .expect("cart");
    let data = ready("pig");
    if let Some(Ext::Cart(c)) = s.game.entities.get_mut(cart).and_then(|e| e.ext_mut()) {
        c.spawner = data;
    }
    tick_cart(&mut s.game, cart);
    assert!(count(&mut s, "minecraft:pig") > 0, "the cart spawned pigs");
    let delay = match s.game.entities.get(cart).and_then(|e| e.ext()) {
        Some(Ext::Cart(c)) => short(&c.spawner, "Delay"),
        _ => -1,
    };
    assert!((200..800).contains(&delay), "cart delay {delay}");
}

#[test]
fn eggs_point_a_spawner_block_at_a_type() {
    let (mut s, pid, y) = world("egg");
    let at = [0, y, 3];
    place(&mut s, at, Compound::new());
    let set = s
        .game
        .with_level(|l| use_egg(l, at, "minecraft:cow", None, pid));
    assert_eq!(set, Some(true));
    let d = data_at(&mut s, at);
    let next = d
        .get("SpawnData")
        .and_then(SpawnData::from_tag)
        .expect("entry");
    assert_eq!(next.id(), Some("minecraft:cow"));
    // A block that is no spawner leaves the egg to spawn its mob.
    let set = s
        .game
        .with_level(|l| use_egg(l, [0, y - 1, 3], "minecraft:cow", None, pid));
    assert_eq!(set, None);
}

#[test]
fn eggs_point_a_trial_spawner_at_a_type() {
    let (mut s, pid, y) = world("trial-egg");
    let at = [1, y, -3];
    let state = magnetite_data::blocks::default_state("trial_spawner").expect("trial spawner");
    let state = magnetite_block::state::with(state, "trial_spawner_state", "active");
    let mut data = Compound::new();
    data.insert(
        "normal_config".into(),
        Tag::String("minecraft:trial_chamber/breeze/normal".into()),
    );
    data.insert("total_mobs_spawned".into(), Tag::Int(3));
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, state, 3);
        l.set_block_entity(
            at,
            BlockEntity {
                kind: "minecraft:trial_spawner".into(),
                data,
            },
        );
    });
    let mut extra = Compound::new();
    extra.insert("NoAI".into(), Tag::Byte(1));
    let set = s
        .game
        .with_level(|l| use_egg(l, at, "minecraft:cow", Some(&extra), pid));
    assert_eq!(set, Some(true));
    let d = data_at(&mut s, at);
    let potential = |key: &str| -> Option<Tag> {
        let c = d.get(key)?.as_compound()?;
        match c.get("spawn_potentials")? {
            Tag::List(l) if l.len() == 1 => l[0].as_compound()?.get("data").cloned(),
            _ => None,
        }
    };
    let mut entity = Compound::new();
    entity.insert("id".into(), Tag::String("minecraft:cow".into()));
    entity.insert("NoAI".into(), Tag::Byte(1));
    let mut want = Compound::new();
    want.insert("entity".into(), Tag::Compound(entity));
    // Both configs spawn the egg mob.
    assert_eq!(
        potential("normal_config"),
        Some(Tag::Compound(want.clone()))
    );
    assert_eq!(potential("ominous_config"), Some(Tag::Compound(want)));
    let normal = d
        .get("normal_config")
        .and_then(Tag::as_compound)
        .expect("inline config");
    assert_eq!(normal.get("total_mobs"), Some(&Tag::Float(2.0)));
    assert_eq!(normal.get("ticks_between_spawn"), Some(&Tag::Int(20)));
    assert!(!normal.contains_key("spawn_range"));
    let ominous = d
        .get("ominous_config")
        .and_then(Tag::as_compound)
        .expect("inline config");
    assert_eq!(ominous.len(), 1, "a default config only gets the entry");
    // The data starts over and the spawner waits again.
    assert_eq!(d.get("total_mobs_spawned"), Some(&Tag::Int(0)));
    let now = s.game.with_level(|l| l.block(at));
    assert_eq!(
        magnetite_block::state::prop(now, "trial_spawner_state"),
        Some("inactive")
    );
}

#[test]
fn pigs_follow_the_animal_rules_without_light_rules() {
    let (mut s, _, y) = world("animals");
    let at = [-2, y, -2];
    let sky = s.game.with_level(|l| l.sky_light([-2, y, -2]));
    let mut data = Compound::new();
    data.insert("SpawnData".into(), entry("pig"));
    data.insert("Delay".into(), Tag::Short(0));
    data.insert("SpawnCount".into(), Tag::Short(8));
    place(&mut s, at, data);
    tick(&mut s, at);
    let pigs = count(&mut s, "minecraft:pig");
    // Grass in daylight lets pigs come.
    if sky > 8 {
        assert!(pigs > 0, "pigs spawn on lit grass");
    } else {
        assert_eq!(pigs, 0);
    }
    // Zombies need the dark.
    crate::survival::rules::set_difficulty(2);
    let mut data = Compound::new();
    data.insert("SpawnData".into(), entry("zombie"));
    data.insert("Delay".into(), Tag::Short(0));
    let at = [-3, y, 3];
    place(&mut s, at, data);
    tick(&mut s, at);
    if sky >= 15 {
        assert_eq!(count(&mut s, "minecraft:zombie"), 0);
    }
}

#[test]
fn mobs_spawned_this_tick_count_toward_the_crowd() {
    let (mut s, _, y) = world("crowd");
    let mut data = ready("pig");
    data.insert("SpawnCount".into(), Tag::Short(8));
    data.insert("MaxNearbyEntities".into(), Tag::Short(2));
    let at = [3, y, 3];
    place(&mut s, at, data);
    tick(&mut s, at);
    let pigs = count(&mut s, "minecraft:pig");
    assert!((1..=2).contains(&pigs), "spawned {pigs} pigs");
    assert!(short(&data_at(&mut s, at), "Delay") >= 200);
}

#[test]
fn players_see_the_puff_of_a_mob_that_just_spawned() {
    use magnetite_protocol::packets::play::{AddEntity, EntityEvent};
    let (mut s, _, y) = world("puff");
    for _ in 0..10 {
        s.tick();
    }
    let at = [3, y, 3];
    // Axolotls never come to a flat world by themselves.
    place(&mut s, at, ready("axolotl"));
    let kind = magnetite_data::entities::by_name("minecraft:axolotl").map(|k| k.id as i32);
    s.drain();
    let mut seen = 0;
    for _ in 0..4 {
        s.tick();
        let packets = s.packets(0);
        let added: Vec<i32> = got_in::<AddEntity>(&packets)
            .filter(|a| Some(a.kind) == kind)
            .map(|a| a.id)
            .collect();
        let puffs: Vec<i32> = got_in::<EntityEvent>(&packets)
            .filter(|e| e.event == 20)
            .map(|e| e.entity_id)
            .collect();
        assert_eq!(added, puffs, "every new one shows its puff once");
        seen += added.len();
    }
    assert!(seen > 0, "some came");
}

// The packets of one type.
fn got_in<P: Packet + magnetite_protocol::Decode>(
    packets: &[Arc<Vec<u8>>],
) -> impl Iterator<Item = P> {
    packets.iter().filter_map(|p| {
        let mut r = p.as_slice();
        let id = magnetite_protocol::read_varint(&mut r).ok()?;
        (id == P::ID).then(|| P::decode(&mut r).ok())?
    })
}
