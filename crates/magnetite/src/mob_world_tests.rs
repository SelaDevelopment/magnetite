// In process checks of sieges, cats, the skeleton trap and the spawn compass.

use crate::game::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::{DamageSource, Vec3};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::ChunkPos;
use magnetite_worldgen::structure::level::{EntitySpawn, FRESH_KEY};

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).expect("block")
}

// A flat world with one player standing at spawn, the player id and the feet level.
fn world(name: &str) -> (TestServer, i32, i32) {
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
    let id = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1].floor() as i32;
    (s, id, y)
}

fn player_block(s: &mut TestServer, id: i32) -> [i32; 3] {
    let p = s.game.entities.get_mut(id).expect("player").pos;
    [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32]
}

// Live entities of a kind.
fn of_kind(s: &mut TestServer, kind: &str) -> Vec<i32> {
    let ents = &mut s.game.entities;
    let mut out: Vec<i32> = ents
        .ids()
        .into_iter()
        .filter(|&id| {
            ents.get(id)
                .is_some_and(|e| e.kind.name == kind && !e.removed && e.is_alive())
        })
        .collect();
    out.sort_unstable();
    out
}

// Beds villagers claimed, homes of a village, on a grid around a block.
fn claimed_homes(s: &mut TestServer, center: [i32; 3], half: i32, step: i32) -> usize {
    let head = magnetite_block::state::with(state("red_bed"), "part", "head");
    let pois = &mut s.game.dims.cur.pois;
    let mut n = 0;
    for dx in (-half..=half).step_by(step as usize) {
        for dz in (-half..=half).step_by(step as usize) {
            let p = [center[0] + dx, center[1], center[2] + dz];
            pois.changed(p, 0, head);
            assert!(pois.take(p), "claim the bed");
            n += 1;
        }
    }
    n
}

#[test]
fn a_siege_needs_a_village_at_night_and_sends_its_zombies() {
    let (mut s, id, _) = world("mw-siege");
    let at = player_block(&mut s, id);
    assert!(
        !crate::mob_world::set_up_siege(&mut s.game),
        "no village, no siege"
    );
    claimed_homes(&mut s, at, 56, 8);
    // Just past midnight, so the night roll stays as set.
    s.game.world.day_time = 18_001;
    assert!(s.game.world_info().sky_darken >= 4, "a dark night");
    assert!(crate::mob_world::set_up_siege(&mut s.game));
    let v = &mut s.game.spawners.village;
    assert_eq!(v.zombies_left, 20, "a spot was found");
    let spot = v.spawn_at;
    let d = f64::from(spot[0] - at[0]).hypot(f64::from(spot[2] - at[2]));
    assert!((31.0..=33.5).contains(&d), "thirty two blocks out, {d}");
    v.siege_tonight = true;
    v.siege_set_up = true;
    v.cat_tick = 100_000;
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(true));
    for _ in 0..80 {
        crate::mob_world::tick(&mut s.game);
    }
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(false));
    let v = &s.game.spawners.village;
    assert_eq!(v.zombies_left, 0);
    assert!(!v.siege_tonight, "the siege ended");
    let zombies = of_kind(&mut s, "minecraft:zombie");
    assert!(
        (10..=20).contains(&zombies.len()),
        "{} zombies",
        zombies.len()
    );
    for z in zombies {
        let p = s.game.entities.get_mut(z).expect("zombie").pos;
        assert!((p.x - f64::from(spot[0])).abs() <= 9.0 && (p.z - f64::from(spot[2])).abs() <= 9.0);
    }
    // Daylight calls it off.
    s.game.world.day_time = 30_000;
    let v = &mut s.game.spawners.village;
    v.siege_tonight = true;
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(true));
    crate::mob_world::tick(&mut s.game);
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(false));
    assert!(!s.game.spawners.village.siege_tonight);
}

#[test]
fn cats_come_to_villages_with_five_claimed_homes() {
    let (mut s, id, y) = world("mw-cats");
    let at = player_block(&mut s, id);
    let spot = [at[0] + 12, y, at[2] + 12];
    // Four homes are not enough.
    claimed_homes(&mut s, [spot[0] - 4, y, spot[2]], 0, 1);
    for dz in [-4, 4, 8] {
        claimed_homes(&mut s, [spot[0] + 4, y, spot[2] + dz], 0, 1);
    }
    assert!(!crate::mob_world::try_cat(&mut s.game, spot));
    assert!(of_kind(&mut s, "minecraft:cat").is_empty());
    claimed_homes(&mut s, [spot[0], y, spot[2] - 8], 0, 1);
    assert!(crate::mob_world::try_cat(&mut s.game, spot));
    let cats = of_kind(&mut s, "minecraft:cat");
    assert_eq!(cats.len(), 1);
    let e = s.game.entities.get_mut(cats[0]).expect("cat");
    assert_eq!(
        [e.pos.x, e.pos.y, e.pos.z],
        [
            f64::from(spot[0]) + 0.5,
            f64::from(y),
            f64::from(spot[2]) + 0.5
        ]
    );
    assert!(!e.mob().expect("mob").x.persistent, "village cats despawn");
    // Five cats around fill the village.
    for i in 0..4 {
        s.game
            .summon(
                "minecraft:cat",
                [f64::from(spot[0] + i), f64::from(y), f64::from(spot[2] + 2)],
            )
            .expect("cat");
    }
    assert!(!crate::mob_world::try_cat(&mut s.game, spot));
}

#[test]
fn a_swamp_hut_gets_one_persistent_cat() {
    let (mut s, id, y) = world("mw-hut");
    let at = player_block(&mut s, id);
    let spot = [at[0] + 20, y, at[2] + 4];
    let c = ChunkPos::new(spot[0] >> 4, spot[2] >> 4);
    let packed = (i64::from(c.z) << 32) | (i64::from(c.x) & 0xffff_ffff);
    let mut piece = Compound::new();
    piece.insert(
        "BB".into(),
        Tag::IntArray(vec![
            spot[0] - 3,
            y - 1,
            spot[2] - 3,
            spot[0] + 3,
            y + 6,
            spot[2] + 3,
        ]),
    );
    let mut start = Compound::new();
    start.insert("Children".into(), Tag::List(vec![Tag::Compound(piece)]));
    let mut starts = Compound::new();
    starts.insert("minecraft:swamp_hut".into(), Tag::Compound(start));
    let mut refs = Compound::new();
    refs.insert("minecraft:swamp_hut".into(), Tag::LongArray(vec![packed]));
    {
        let chunk = s.game.chunks.get_mut(&c).expect("chunk").inner_mut();
        chunk
            .meta
            .structures
            .insert("References".into(), Tag::Compound(refs));
        chunk
            .meta
            .structures
            .insert("starts".into(), Tag::Compound(starts));
    }
    assert!(crate::mob_world::try_cat(&mut s.game, spot));
    let cats = of_kind(&mut s, "minecraft:cat");
    assert_eq!(cats.len(), 1);
    let cat = s.game.entities.get_mut(cats[0]).expect("cat");
    assert!(cat.mob().expect("mob").x.persistent, "a hut cat stays");
    assert!(
        !crate::mob_world::try_cat(&mut s.game, spot),
        "one cat a hut"
    );
    // Outside the hut nothing comes.
    assert!(!crate::mob_world::try_cat(
        &mut s.game,
        [spot[0] + 30, y, spot[2]]
    ));
}

#[test]
fn a_trap_horse_springs_four_invulnerable_horsemen() {
    let (mut s, id, y) = world("mw-trap");
    let at = player_block(&mut s, id);
    let bolt = [
        f64::from(at[0] + 6) + 0.3,
        f64::from(y),
        f64::from(at[2]) + 0.7,
    ];
    crate::mob_world::spawn_trap_horse(&mut s.game, bolt);
    let horses = of_kind(&mut s, "minecraft:skeleton_horse");
    assert_eq!(horses.len(), 1);
    let trap = horses[0];
    let e = s.game.entities.get_mut(trap).expect("horse");
    assert_eq!(e.pos.x, f64::from(at[0] + 6), "the corner of the block");
    crate::mob_world::spring_trap(&mut s.game, trap);
    let horses = of_kind(&mut s, "minecraft:skeleton_horse");
    let riders = of_kind(&mut s, "minecraft:skeleton");
    assert_eq!((horses.len(), riders.len()), (4, 4));
    for &h in &horses {
        let e = s.game.entities.get_mut(h).expect("horse");
        assert_eq!(e.passengers.len(), 1, "every horse has its rider");
        // Only the three new horses are made persistent.
        let m = e.mob().expect("mob");
        if h != trap {
            assert!(m.x.persistent);
            assert_eq!(m.invulnerable_time, 60);
        }
    }
    let src = DamageSource::mob_attack(id, Vec3::new(0.0, 0.0, 0.0));
    for &r in &riders {
        let e = s.game.entities.get_mut(r).expect("skeleton");
        assert!(e.vehicle.is_some_and(|v| horses.contains(&v)));
        assert!(!e.equipment(magnetite_entity::mob::equip::HEAD).is_empty());
        let m = e.mob().expect("mob");
        assert_eq!(
            m.invulnerable_time,
            crate::mob_world::TRAP_INVULNERABLE_TICKS
        );
        assert!(m.x.persistent);
        let hp = m.health;
        let mut fx = Vec::new();
        assert!(!e.hurt(&src, 4.0, 1, &mut fx), "the strike spares them");
        assert_eq!(e.mob().expect("mob").health, hp);
    }
    // After sixty ticks a hit lands again.
    for _ in 0..61 {
        s.tick();
    }
    let r = riders[0];
    let e = s.game.entities.get_mut(r).expect("skeleton");
    let hp = e.mob().expect("mob").health;
    let mut fx = Vec::new();
    assert!(e.hurt(&src, 4.0, 200, &mut fx));
    assert!(e.mob().expect("mob").health < hp);
}

#[test]
fn the_invulnerable_tag_saves_and_spares_all_but_creative_players() {
    let (mut s, pid, y) = world("mw-invulnerable");
    let mut tag = Compound::new();
    tag.insert("Invulnerable".into(), Tag::from(true));
    let e = magnetite_entity::nbt::entity_from_nbt("minecraft:zombie", Vec3::ZERO, &tag, 9)
        .expect("zombie");
    assert!(e.mob().expect("mob").invulnerable);
    let saved = magnetite_entity::nbt::entity_to_nbt(&e).expect("saved");
    assert_eq!(saved.get("Invulnerable"), Some(&Tag::from(true)));
    // A pig wears no armor, so hits land whole.
    let z = s
        .game
        .summon("minecraft:pig", [3.5, f64::from(y), 0.5])
        .expect("pig");
    let hp = |s: &mut TestServer| {
        let e = s.game.entities.get_mut(z).expect("pig");
        e.mob().expect("mob").health
    };
    s.game
        .entities
        .get_mut(z)
        .and_then(|e| e.mob_mut())
        .expect("mob")
        .invulnerable = true;
    let full = hp(&mut s);
    let at = s.game.entities.get_mut(pid).expect("player").pos;
    let hit = DamageSource::player_attack(pid, at);
    assert!(!s.game.hurt_entity_hit(z, hit, 5.0));
    assert_eq!(hp(&mut s), full, "a survival player cannot hurt it");
    s.game
        .set_game_mode(pid, magnetite_command::GameMode::Creative);
    assert!(s.game.hurt_entity_hit(z, hit, 5.0));
    assert_eq!(hp(&mut s), full - 5.0, "a creative player can");
    s.game
        .set_game_mode(pid, magnetite_command::GameMode::Survival);
    // Sources that bypass invulnerability still kill it.
    assert!(
        s.game
            .hurt_entity_hit(z, DamageSource::out_of_world(), 100.0)
    );
    assert!(!s.game.entities.get_mut(z).is_some_and(|e| e.is_alive()));
}

#[test]
fn a_joining_player_gets_the_spawn_its_compass_points_at() {
    use magnetite_protocol::packets::play::SetDefaultSpawnPosition;
    use magnetite_protocol::{Decode, Packet};
    let mut s = TestServer::new("mw-compass");
    s.join(0, 1, false);
    s.tick();
    let spawn = s.game.world.spawn;
    let got: Vec<SetDefaultSpawnPosition> = s
        .packets(0)
        .iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == SetDefaultSpawnPosition::ID).then_some(())?;
            SetDefaultSpawnPosition::decode(&mut r).ok()
        })
        .collect();
    assert_eq!(got.len(), 1, "sent once at login");
    let p = &got[0].pos;
    assert_eq!(p.dimension, "minecraft:overworld");
    assert_eq!([p.pos.x, p.pos.y, p.pos.z], spawn);
}

#[test]
fn a_lodestone_compass_forgets_a_missing_lodestone() {
    use magnetite_protocol::types::{BlockPos, ComponentValue, GlobalPos, LodestoneTracker};
    let (mut s, pid, y) = world("mw-lodestone");
    let compass = magnetite_data::registries::ITEM
        .id("compass")
        .expect("compass") as i32;
    let mut stack = magnetite_protocol::types::ItemStack::new(compass, 1);
    let target = |x: i32| {
        ComponentValue::Lodestone(LodestoneTracker {
            target: Some(GlobalPos {
                dimension: "minecraft:overworld".into(),
                pos: BlockPos { x, y, z: 0 },
            }),
            tracked: true,
        })
    };
    magnetite_inventory::stack::set_component(&mut stack, "lodestone_tracker", target(2));
    // A lodestone at the first target keeps it.
    let lodestone = state("lodestone");
    s.game
        .with_level(|l| magnetite_block::set_block(l, [2, y, 0], lodestone, 3));
    s.game.dims.cur.pois.changed([2, y, 0], 0, lodestone);
    let p = s.game.entities.get_mut(pid).expect("player");
    let sel = p.player().expect("player").inventory.selected;
    crate::mobs::set_slot(p, sel, stack.clone());
    s.game.compass_tick();
    let slot = |s: &mut TestServer| {
        let p = s.game.entities.get_mut(pid).expect("player");
        p.player().expect("player").inventory.slots[sel].clone()
    };
    assert_eq!(
        magnetite_inventory::stack::component(&slot(&mut s), "lodestone_tracker"),
        Some(&target(2))
    );
    let mut lost = stack.clone();
    magnetite_inventory::stack::set_component(&mut lost, "lodestone_tracker", target(5));
    let p = s.game.entities.get_mut(pid).expect("player");
    crate::mobs::set_slot(p, sel, lost);
    s.game.compass_tick();
    assert_eq!(
        magnetite_inventory::stack::component(&slot(&mut s), "lodestone_tracker"),
        Some(&ComponentValue::Lodestone(LodestoneTracker {
            target: None,
            tracked: true,
        }))
    );
}

// Places mobs the way a structure does and returns their ids.
fn placed(s: &mut TestServer, spawn: &EntitySpawn, count: usize) -> Vec<i32> {
    let (x, _, z) = spawn.pos;
    let tags = vec![spawn.to_nbt(); count];
    let chunk = ChunkPos::new(x >> 4, z >> 4);
    s.game.spawn_saved_entities(vec![(chunk, tags)]);
    of_kind(s, &spawn.id)
}

fn hand(s: &mut TestServer, id: i32) -> &'static str {
    let e = s.game.entities.get(id).expect("mob");
    let held = e.equipment(0);
    if held.is_empty() {
        return "";
    }
    magnetite_entity::item_info::item_name(held.item)
}

#[test]
fn structure_mobs_come_with_gear_and_stay() {
    let (mut s, id, _) = world("mw-structure");
    let p = player_block(&mut s, id);
    let at = (p[0] + 3, p[1], p[2]);
    let ids = placed(&mut s, &EntitySpawn::mob("minecraft:vindicator", at), 1);
    assert_eq!(hand(&mut s, ids[0]), "iron_axe");
    let e = s.game.entities.get(ids[0]).expect("mob");
    assert!(e.mob().expect("mob").x.persistent);
    let saved = magnetite_entity::nbt::entity_to_nbt(e).expect("saved");
    assert!(!saved.contains_key(FRESH_KEY), "it is rolled once");

    // Templates hold full saves, whose gear is rolled all the same.
    let template = |kind: &str, weapon: Option<&str>| {
        let mut spawn = EntitySpawn::mob(kind, at);
        let nbt = spawn.nbt.get_or_insert_default();
        nbt.insert("Health".into(), Tag::Float(16.0));
        if let Some(w) = weapon {
            let mut item = Compound::new();
            item.insert("id".into(), Tag::String(w.into()));
            item.insert("count".into(), Tag::Int(1));
            let mut gear = Compound::new();
            gear.insert("mainhand".into(), Tag::Compound(item));
            nbt.insert("equipment".into(), Tag::Compound(gear));
        }
        spawn
    };
    let ids = placed(&mut s, &template("minecraft:piglin_brute", None), 1);
    assert_eq!(hand(&mut s, ids[0]), "golden_axe");
    let crossbow = template("minecraft:piglin", Some("minecraft:crossbow"));
    let ids = placed(&mut s, &crossbow, 60);
    assert_eq!(ids.len(), 60);
    let mut helmets = 0;
    for id in ids {
        assert_eq!(hand(&mut s, id), "crossbow");
        let e = s.game.entities.get(id).expect("mob");
        assert!(!e.is_young(), "bastions hold no babies");
        helmets += usize::from(!e.equipment(5).is_empty());
    }
    assert!((1..30).contains(&helmets), "{helmets} of 60 wear a helmet");
}

#[test]
fn structure_horses_differ_and_saved_ones_do_not_change() {
    let (mut s, id, _) = world("mw-horses");
    let p = player_block(&mut s, id);
    let at = (p[0] + 3, p[1], p[2]);
    let health = |s: &mut TestServer, ids: &[i32]| -> Vec<i32> {
        let full = |&id: &i32| s.game.entities.get(id)?.mob().map(|m| m.max_health as i32);
        let mut all: Vec<i32> = ids.iter().filter_map(full).collect();
        all.sort_unstable();
        all.dedup();
        all
    };
    let mut horse = EntitySpawn::mob("minecraft:horse", at);
    let ids = placed(&mut s, &horse, 20);
    assert!(health(&mut s, &ids).len() > 3);
    for id in ids {
        s.game.remove_entity(id);
    }
    horse.fresh = false;
    let ids = placed(&mut s, &horse, 20);
    assert_eq!(health(&mut s, &ids).len(), 1);
}
