// Trial spawner mob tracking, waves and rewards on a small in memory level.

use super::super::util::item_name;
use super::*;
use crate::state::default_of;
use std::cell::Cell;
use std::collections::HashMap;

const AT: Pos = [0, 5, 0];

struct Ent {
    id: i32,
    uuid: u128,
    kind: String,
    pos: [f64; 3],
    alive: bool,
    // False once it went to another dimension.
    here: bool,
    player: Option<PlayerFacts>,
}

// Air everywhere.
struct World {
    blocks: HashMap<Pos, u32>,
    be: HashMap<Pos, BlockEntity>,
    ents: Vec<Ent>,
    time: i64,
    seed: u64,
    next_id: i32,
    events: Vec<(i32, i32)>,
    items: usize,
    lookups: Cell<usize>,
    scans: Cell<usize>,
    // Gear block code put on spawned mobs.
    equips: Vec<(i32, Gear)>,
    // Mobs told to drop the gear they keep.
    preserved: Vec<i32>,
    // Plugins cancel every spawn.
    cancel: bool,
    world_seed: i64,
    // Block light and sky light everywhere.
    light: (i32, i32),
    // Block entity writes clients hear of and quiet ones.
    told: usize,
    quiet: usize,
}

impl World {
    fn new(state: &str, ominous: bool) -> World {
        let s = state::with(
            state::with(
                default_of("minecraft:trial_spawner"),
                "trial_spawner_state",
                state,
            ),
            "ominous",
            if ominous { "true" } else { "false" },
        );
        let mut data = Compound::new();
        data.insert(
            "normal_config".into(),
            Tag::String("minecraft:trial_chamber/melee/zombie/normal".into()),
        );
        data.insert(
            "ominous_config".into(),
            Tag::String("minecraft:trial_chamber/melee/zombie/ominous".into()),
        );
        let mut w = World {
            blocks: HashMap::new(),
            be: HashMap::new(),
            ents: Vec::new(),
            time: 1000,
            seed: 11,
            next_id: 100,
            events: Vec::new(),
            items: 0,
            lookups: Cell::new(0),
            scans: Cell::new(0),
            equips: Vec::new(),
            preserved: Vec::new(),
            cancel: false,
            world_seed: 0,
            light: (0, 15),
            told: 0,
            quiet: 0,
        };
        w.blocks.insert(AT, s);
        w.be.insert(
            AT,
            BlockEntity {
                kind: "minecraft:trial_spawner".into(),
                data,
            },
        );
        w
    }

    fn mob(&mut self, uuid: u128, pos: [f64; 3]) -> i32 {
        self.next_id += 1;
        self.ents.push(Ent {
            id: self.next_id,
            uuid,
            kind: "minecraft:zombie".into(),
            pos,
            alive: true,
            here: true,
            player: None,
        });
        self.next_id
    }

    fn player(&mut self, uuid: u128, pos: [f64; 3]) {
        self.next_id += 1;
        let facts = PlayerFacts {
            uuid,
            creative: false,
            spectator: false,
            eye: [pos[0], pos[1] + 1.62, pos[2]],
            trial_omen: false,
            bad_omen: None,
        };
        self.ents.push(Ent {
            id: self.next_id,
            uuid,
            kind: "minecraft:player".into(),
            pos,
            alive: true,
            here: true,
            player: Some(facts),
        });
    }

    fn data(&mut self) -> &mut Compound {
        &mut self.be.get_mut(&AT).expect("spawner").data
    }

    fn long(&self, key: &str) -> i64 {
        self.be[&AT]
            .data
            .get(key)
            .and_then(Tag::as_i64)
            .unwrap_or(0)
    }

    // Tracked mobs with the ids remembered for them.
    fn tracking(&mut self, mobs: &[(u128, i32)], ticked: bool) {
        let now = self.time;
        let d = self.data();
        d.insert(
            "current_mobs".into(),
            Tag::List(mobs.iter().map(|m| uuid_tag(m.0)).collect()),
        );
        d.insert(
            MOB_IDS.into(),
            Tag::IntArray(mobs.iter().map(|m| m.1).collect()),
        );
        if ticked {
            d.insert(TICKED.into(), Tag::Long(now - 1));
        }
    }

    fn current(&self) -> Vec<u128> {
        uuids(&self.be[&AT], "current_mobs")
    }

    fn state(&self) -> &'static str {
        state::prop(self.blocks[&AT], "trial_spawner_state").unwrap_or("?")
    }

    fn tick(&mut self) {
        tick_trial_spawner(self, AT);
        self.time += 1;
    }

    fn rand(&mut self) -> u64 {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.seed >> 33
    }

    fn found(e: &Ent) -> TrackedEntity {
        TrackedEntity {
            id: e.id,
            kind: e.kind.clone(),
            pos: e.pos,
            alive: e.alive,
            persistent: false,
        }
    }
}

impl Level for World {
    fn block(&self, pos: Pos) -> u32 {
        self.blocks.get(&pos).copied().unwrap_or(0)
    }
    fn write(&mut self, pos: Pos, state: u32) -> Option<u32> {
        let old = self.block(pos);
        self.blocks.insert(pos, state);
        Some(old)
    }
    fn is_loaded(&self, _pos: Pos) -> bool {
        true
    }
    fn block_entity(&self, pos: Pos) -> Option<&BlockEntity> {
        self.be.get(&pos)
    }
    fn block_entity_mut(&mut self, pos: Pos) -> Option<&mut BlockEntity> {
        self.told += 1;
        self.be.get_mut(&pos)
    }
    fn block_entity_quiet(&mut self, pos: Pos) -> Option<&mut BlockEntity> {
        self.quiet += 1;
        self.be.get_mut(&pos)
    }
    fn block_light(&self, _pos: Pos) -> i32 {
        self.light.0
    }
    fn sky_light(&self, _pos: Pos) -> i32 {
        self.light.1
    }
    fn world_seed(&self) -> i64 {
        self.world_seed
    }
    fn drop_preserved_equipment(&mut self, id: i32) {
        // Gear drops before the mob goes.
        assert!(self.ents.iter().any(|e| e.id == id));
        self.preserved.push(id);
    }
    fn set_block_entity(&mut self, pos: Pos, be: BlockEntity) {
        self.be.insert(pos, be);
    }
    fn remove_block_entity(&mut self, pos: Pos) -> Option<BlockEntity> {
        self.be.remove(&pos)
    }
    fn game_time(&self) -> i64 {
        self.time
    }
    fn next_int(&mut self, bound: i32) -> i32 {
        (self.rand() % bound.max(1) as u64) as i32
    }
    fn next_float(&mut self) -> f32 {
        (self.rand() % 1000) as f32 / 1000.0
    }
    fn next_double(&mut self) -> f64 {
        (self.rand() % 1000) as f64 / 1000.0
    }
    fn schedule_tick(&mut self, _p: Pos, _b: u32, _d: i32, _pr: i8) {}
    fn schedule_fluid_tick(&mut self, _p: Pos, _f: u32, _d: i32) {}
    fn has_scheduled_tick(&self, _p: Pos, _b: u32) -> bool {
        false
    }
    fn level_event(&mut self, event: i32, _p: Pos, data: i32) {
        self.events.push((event, data));
    }
    fn block_event(&mut self, _p: Pos, _b: u32, _b0: u8, _b1: u8) {}
    fn sound(&mut self, _pos: [f64; 3], _sound: &str, _v: f32, _p: f32) {}
    fn spawn_item(&mut self, _pos: [f64; 3], _item: ItemStack) {
        self.items += 1;
    }
    fn spawn_entity(&mut self, kind: &str, _p: [f64; 3], _d: Compound) {
        self.items += usize::from(kind == "minecraft:item");
    }
    fn spawn_trial_mob(&mut self, mob: TrialMob<'_>) -> Option<i32> {
        if self.cancel {
            return None;
        }
        let mut one = BlockEntity {
            kind: String::new(),
            data: Compound::new(),
        };
        one.data.insert(
            "current_mobs".into(),
            Tag::List(vec![mob.data.get("UUID").cloned().expect("a uuid")]),
        );
        let uuid = uuids(&one, "current_mobs")[0];
        let id = self.mob(uuid, mob.at);
        self.ents.last_mut().expect("mob").kind = mob.kind.to_owned();
        if !mob.gear.is_empty() {
            self.equips.push((id, mob.gear));
        }
        Some(id)
    }
    fn place_feature(&mut self, _f: &str, _p: Pos) -> bool {
        false
    }
    fn raw_brightness(&self, _p: Pos) -> i32 {
        15
    }
    fn is_raining_at(&self, _p: Pos) -> bool {
        false
    }
    fn entities_in_box(&self, min: [f64; 3], max: [f64; 3]) -> Vec<EntityRef> {
        self.ents
            .iter()
            .filter(|e| {
                e.here && e.alive && (0..3).all(|i| e.pos[i] >= min[i] && e.pos[i] <= max[i])
            })
            .map(|e| EntityRef {
                id: e.id,
                kind: e.kind.clone(),
                pos: e.pos,
                living: true,
                spectator: false,
                ignores_triggers: false,
                on_ground: true,
            })
            .collect()
    }
    fn player_facts(&self, id: i32) -> Option<PlayerFacts> {
        self.ents.iter().find(|e| e.id == id)?.player
    }
    fn tracked_entity(&self, id: i32, uuid: u128) -> Option<TrackedEntity> {
        self.lookups.set(self.lookups.get() + 1);
        let e = self.ents.iter().find(|e| e.id == id)?;
        (e.uuid == uuid && e.here).then(|| World::found(e))
    }
    fn find_uuids(&self, uuids: &[u128]) -> Vec<Option<TrackedEntity>> {
        self.scans.set(self.scans.get() + 1);
        uuids
            .iter()
            .map(|u| {
                self.ents
                    .iter()
                    .find(|e| e.uuid == *u && e.here)
                    .map(World::found)
            })
            .collect()
    }
    fn discard_entity(&mut self, id: i32, _: magnetite_entity::Gone) {
        self.ents.retain(|e| e.id != id);
    }
}

#[test]
fn mobs_that_leave_die_unload_or_change_dimension_stop_counting() {
    let mut w = World::new("active", false);
    // Detection stays off on this tick.
    w.time = 1001;
    w.player(1, [2.0, 5.0, 2.0]);
    w.data()
        .insert("registered_players".into(), Tag::List(vec![uuid_tag(1)]));
    w.data().insert("total_mobs_spawned".into(), Tag::Int(6));
    let near = w.mob(10, [30.5, 5.0, 30.5]);
    let edge = w.mob(11, [47.9, 5.0, 0.5]);
    let far = w.mob(12, [48.1, 5.0, 0.5]);
    let dead = w.mob(13, [3.0, 5.0, 3.0]);
    let gone = w.mob(14, [3.0, 5.0, 3.0]);
    let away = w.mob(15, [3.0, 5.0, 3.0]);
    w.ents
        .iter_mut()
        .find(|e| e.id == dead)
        .expect("dead")
        .alive = false;
    w.ents.retain(|e| e.id != gone);
    w.ents.iter_mut().find(|e| e.id == away).expect("away").here = false;
    w.tracking(
        &[
            (10, near),
            (11, edge),
            (12, far),
            (13, dead),
            (14, gone),
            (15, away),
        ],
        true,
    );
    w.tick();
    // The spawner still counts the mob 42 blocks off diagonally and the one 47 blocks out.
    assert_eq!(w.current(), [10, 11]);
    // Losing mobs delays the next spawn.
    assert_eq!(w.long("next_mob_spawns_at"), 1001 + 20);
    // A spawner that ticked last tick looks each mob up by id.
    assert_eq!((w.lookups.get(), w.scans.get()), (6, 0));
    assert_eq!(w.state(), "active");
    // Once the rest are gone the wave is done and the rewards come next.
    w.ents.retain(|e| e.player.is_some());
    w.tick();
    assert!(w.current().is_empty());
    assert_eq!(w.state(), "waiting_for_reward_ejection");
    assert_eq!(w.long("cooldown_ends_at"), 1002 + 36000);
    assert_eq!(w.long("total_mobs_spawned"), 0);
}

#[test]
fn a_spawner_back_from_unload_finds_its_mobs_by_uuid() {
    let mut w = World::new("active", false);
    w.time = 1001;
    w.player(1, [2.0, 5.0, 2.0]);
    w.data()
        .insert("registered_players".into(), Tag::List(vec![uuid_tag(1)]));
    w.data().insert("total_mobs_spawned".into(), Tag::Int(6));
    // The mob loaded again under a new id.
    let now_id = w.mob(20, [5.5, 5.0, 5.5]);
    w.tracking(&[(20, 3)], false);
    w.tick();
    assert_eq!(w.current(), [20]);
    assert_eq!(w.scans.get(), 1);
    assert_eq!(w.long("next_mob_spawns_at"), 0, "nothing was lost");
    match w.be[&AT].data.get(MOB_IDS) {
        Some(Tag::IntArray(ids)) => assert_eq!(ids, &[now_id]),
        other => panic!("{other:?}"),
    }
    // From now on the id is enough.
    w.tick();
    assert_eq!((w.scans.get(), w.current().len()), (1, 1));
    // An id that names nothing on a spawner that kept ticking means the mob unloaded.
    w.ents.retain(|e| e.id != now_id);
    w.mob(20, [5.5, 5.0, 5.5]);
    w.tick();
    assert!(w.current().is_empty());
    assert_eq!(w.scans.get(), 1);
}

#[test]
fn spawned_mobs_are_tracked_under_the_id_they_get() {
    let mut w = World::new("active", false);
    w.time = 1001;
    w.player(1, [2.0, 5.0, 2.0]);
    w.data()
        .insert("registered_players".into(), Tag::List(vec![uuid_tag(1)]));
    let mut spawned = 0;
    for _ in 0..200 {
        w.tick();
        spawned = w.current().len();
        if spawned == 3 {
            break;
        }
    }
    // Three at once for one player.
    assert_eq!(spawned, 3);
    assert_eq!(w.scans.get(), 0, "spawned mobs never need a scan");
    assert_eq!(w.long("total_mobs_spawned"), 3);
    let flames = w.events.iter().filter(|e| e.0 == 3011).count();
    assert_eq!(flames, 3);
    // The next mob shows in the spawner.
    let shown = match w.be[&AT].data.get("spawn_data") {
        Some(Tag::Compound(c)) => Data::entity_id(c).map(str::to_owned),
        _ => None,
    };
    assert_eq!(shown.as_deref(), Some("minecraft:zombie"));
    // No more while three are up.
    for _ in 0..40 {
        w.tick();
    }
    assert_eq!(w.current().len(), 3);
}

#[test]
fn rewards_go_out_once_per_detected_player_from_one_table() {
    let mut w = World::new("ejecting_reward", false);
    w.data().insert(
        "registered_players".into(),
        Tag::List(vec![uuid_tag(1), uuid_tag(2)]),
    );
    let start = 1000;
    w.data()
        .insert("cooldown_ends_at".into(), Tag::Long(start + 36000));
    w.time = start + 41;
    let mut ejected = Vec::new();
    for _ in 0..200 {
        let before = w.events.iter().filter(|e| e.0 == 3014).count();
        w.tick();
        if w.events.iter().filter(|e| e.0 == 3014).count() > before {
            ejected.push(w.time - 1 - start);
        }
        if w.state() == "cooldown" {
            break;
        }
    }
    assert_eq!(ejected, [60, 90]);
    assert_eq!(w.state(), "cooldown");
    assert!(w.items > 0);
    assert!(w.be[&AT].data.get("ejecting_loot_table").is_none());
}

#[test]
fn becoming_ominous_burns_the_old_wave() {
    let mut w = World::new("active", false);
    // Detection runs on this tick.
    w.time = 1015;
    w.player(1, [2.0, 5.0, 2.0]);
    w.ents
        .last_mut()
        .expect("player")
        .player
        .as_mut()
        .expect("facts")
        .trial_omen = true;
    let m = w.mob(30, [3.5, 5.0, 3.5]);
    w.tracking(&[(30, m)], true);
    w.data()
        .insert("registered_players".into(), Tag::List(vec![uuid_tag(1)]));
    w.tick();
    assert_eq!(state::prop(w.blocks[&AT], "ominous"), Some("true"));
    assert!(w.current().is_empty());
    assert!(w.ents.iter().all(|e| e.id != m), "the mob was discarded");
    assert!(w.events.contains(&(3012, 0)));
    // It dropped the gear it keeps before it went.
    assert_eq!(w.preserved, [m]);
    // The ominous zombie config waits twenty ticks.
    assert_eq!(w.long("next_mob_spawns_at"), 1015 + 20);
}

// An active spawner with one registered player next to it.
fn active_with_player(ominous: bool) -> World {
    let mut w = World::new("active", ominous);
    w.time = 1001;
    w.player(1, [2.0, 5.0, 2.0]);
    w.data()
        .insert("registered_players".into(), Tag::List(vec![uuid_tag(1)]));
    w
}

// Ticks until the spawner tracks a mob.
fn run_until_spawn(w: &mut World, ticks: usize) -> bool {
    for _ in 0..ticks {
        w.tick();
        if !w.current().is_empty() {
            return true;
        }
    }
    false
}

fn compound(pairs: Vec<(&str, Tag)>) -> Compound {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

// A one husk config written inline.
fn inline_husk(rules: Option<Compound>) -> Compound {
    let entity = compound(vec![("id", Tag::String("minecraft:husk".into()))]);
    let mut data = compound(vec![("entity", Tag::Compound(entity))]);
    if let Some(r) = rules {
        data.insert("custom_spawn_rules".into(), Tag::Compound(r));
    }
    let entry = compound(vec![("data", Tag::Compound(data)), ("weight", Tag::Int(1))]);
    compound(vec![
        ("spawn_potentials", Tag::List(vec![Tag::Compound(entry)])),
        ("total_mobs", Tag::Float(1.0)),
        ("simultaneous_mobs", Tag::Float(1.0)),
        ("ticks_between_spawn", Tag::Int(5)),
    ])
}

fn with_inline(rules: Option<Compound>, light: (i32, i32)) -> World {
    let mut w = active_with_player(false);
    w.light = light;
    w.data()
        .insert("normal_config".into(), Tag::Compound(inline_husk(rules)));
    w
}

#[test]
fn ominous_mobs_wear_the_gear_of_their_equipment_table() {
    let mut w = active_with_player(true);
    assert!(run_until_spawn(&mut w, 200));
    let (id, gear) = w.equips.first().expect("gear for the mob").clone();
    let zombie = w.ents.iter().find(|e| e.kind == "minecraft:zombie");
    assert_eq!(Some(id), zombie.map(|e| e.id));
    // The melee table always hands out a sword and the config keeps all of it on death.
    assert!(
        gear.iter()
            .any(|(slot, s, _)| *slot == 0 && item_name(s).ends_with("_sword"))
    );
    assert!(gear.iter().all(|g| g.2 == Some(0.0)), "{gear:?}");
    // The normal config has no table.
    let mut n = active_with_player(false);
    assert!(run_until_spawn(&mut n, 200));
    assert!(n.equips.is_empty());
}

#[test]
fn inline_configs_spawn_like_registry_ones() {
    let mut w = with_inline(None, (0, 15));
    assert!(run_until_spawn(&mut w, 200));
    assert_eq!(
        w.ents.last().map(|e| e.kind.as_str()),
        Some("minecraft:husk")
    );
    // One mob in total.
    for _ in 0..60 {
        w.tick();
    }
    assert_eq!(w.long("total_mobs_spawned"), 1);
    let husks = w.ents.iter().filter(|e| e.kind == "minecraft:husk").count();
    assert_eq!(husks, 1);
}

#[test]
fn custom_spawn_rules_keep_mobs_to_their_light() {
    let block = |lo: i32, hi: i32| {
        compound(vec![(
            "block_light_limit",
            Tag::List(vec![Tag::Int(lo), Tag::Int(hi)]),
        )])
    };
    let dark_sky = compound(vec![(
        "sky_light_limit",
        Tag::Compound(compound(vec![
            ("min_inclusive", Tag::Int(0)),
            ("max_inclusive", Tag::Int(4)),
        ])),
    )]);
    let mut lit_only = with_inline(Some(block(8, 15)), (0, 15));
    assert!(
        !run_until_spawn(&mut lit_only, 200),
        "too dark for the rule"
    );
    let mut lit = with_inline(Some(block(8, 15)), (12, 15));
    assert!(run_until_spawn(&mut lit, 200));
    let mut night = with_inline(Some(dark_sky.clone()), (0, 15));
    assert!(!run_until_spawn(&mut night, 200), "the sky is too bright");
    let mut cave = with_inline(Some(dark_sky), (0, 3));
    assert!(run_until_spawn(&mut cave, 200));
    // A plain number is a range of one value.
    let exact = compound(vec![("block_light_limit", Tag::Int(7))]);
    let mut seven = with_inline(Some(exact), (7, 15));
    assert!(run_until_spawn(&mut seven, 200));
}

#[test]
fn ominous_item_drops_follow_the_world_seed_and_area() {
    let table = "minecraft:spawners/trial_chamber/items_to_drop_when_ominous";
    let mut w = World::new("active", true);
    let at = |w: &mut World, seed: i64, pos: Pos| {
        w.world_seed = seed;
        let before = w.seed;
        let items = dispensing(w, table, pos);
        assert_eq!(
            w.seed, before,
            "a seeded roll leaves the level random alone"
        );
        items
    };
    let here = at(&mut w, 42, [5, 5, 5]);
    assert!(!here.is_empty());
    // The whole thirty by twenty by thirty cell drops the same.
    assert_eq!(at(&mut w, 42, [29, 19, 29]), here);
    // The seed is the world seed plus the packed cell.
    let cell = as_long([1, -1, 0]);
    let want: Vec<(ItemStack, i32)> = roll_loot_seeded(
        table,
        &LootContext::default(),
        &mut Rng::new(42i64.wrapping_add(cell) as u64),
    )
    .into_iter()
    .map(|s| {
        let n = s.count.max(1);
        let mut one = s;
        one.count = 1;
        (one, n)
    })
    .collect();
    assert_eq!(at(&mut w, 42, [30, -1, 29]), want);
    let others: Vec<_> = (0..8).map(|s| at(&mut w, 1000 + s, [5, 5, 5])).collect();
    assert!(others.iter().any(|o| *o != here));
}

#[test]
fn clients_see_the_next_spawn_time_only_while_active() {
    let mut data = Compound::new();
    data.insert("next_mob_spawns_at".into(), Tag::Long(1234));
    data.insert("registered_players".into(), Tag::List(vec![uuid_tag(1)]));
    data.insert(
        "spawn_data".into(),
        Tag::Compound(compound(vec![("entity", Tag::Compound(Compound::new()))])),
    );
    let be = BlockEntity {
        kind: "minecraft:trial_spawner".into(),
        data,
    };
    let base = default_of("minecraft:trial_spawner");
    let of = |s: &str| {
        let state = state::with(base, "trial_spawner_state", s);
        magnetite_world::Chunk::block_entity_update(&be, state)
            .expect("a block entity type")
            .1
    };
    let active = of("active");
    assert_eq!(active.get("next_mob_spawns_at"), Some(&Tag::Long(1234)));
    assert!(active.get("spawn_data").is_some());
    assert!(active.get("registered_players").is_none());
    for s in ["waiting_for_players", "cooldown", "ejecting_reward"] {
        assert!(of(s).get("next_mob_spawns_at").is_none(), "{s}");
    }
}

#[test]
fn a_spawn_a_plugin_cancels_is_never_counted() {
    let mut w = active_with_player(false);
    w.cancel = true;
    for _ in 0..200 {
        w.tick();
        assert!(w.current().is_empty());
    }
    assert_eq!(w.long("total_mobs_spawned"), 0);
    assert!(!w.events.iter().any(|e| e.0 == 3011));
    assert_eq!(w.state(), "active");
    w.cancel = false;
    assert!(run_until_spawn(&mut w, 200));
    assert_eq!(w.long("total_mobs_spawned"), 1);
}

#[test]
fn clients_hear_of_the_spawner_only_when_vanilla_tells_them() {
    let mut w = World::new("waiting_for_players", false);
    for _ in 0..40 {
        w.tick();
    }
    // Only the first pick of the shown mob is news.
    assert_eq!((w.told, w.quiet), (1, 39));
    // A state change sends the data along with the block.
    w.player(1, [2.0, 5.0, 2.0]);
    for _ in 0..40 {
        w.tick();
    }
    assert_eq!(w.state(), "active");
    assert_eq!(w.told, 2);
}

#[test]
fn spawners_see_players_through_glass_and_bars() {
    let mut w = World::new("waiting_for_players", false);
    let eye = [0.5, 5.5, 6.5];
    let between = [0, 5, 3];
    assert!(in_sight(&w, AT, eye));
    let hides = |w: &mut World, name: &str| {
        w.blocks
            .insert(between, default_of(&format!("minecraft:{name}")));
        !in_sight(w, AT, eye)
    };
    for clear in ["glass", "red_stained_glass", "iron_bars", "powder_snow"] {
        assert!(!hides(&mut w, clear), "{clear}");
    }
    for solid in ["stone", "mud", "oak_leaves"] {
        assert!(hides(&mut w, solid), "{solid}");
    }
}
