// Unit tests of the creaking heart hurt call and the twitching death of its creaking.

use super::*;
use crate::level::{EntityRef, PlayerFacts};
use crate::ticking::testlevel::TestLevel;
use magnetite_entity::gameevent::Emission;
use magnetite_nbt::Compound;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

/// Uuid of the creaking that guards the heart.
const UUID: u128 = 0x1234;
/// Network id of that creaking.
const CREAKING: i32 = 40;
/// The heart sits here.
const HEART: Pos = [0, 5, 0];

// The test level that also sees the creaking and keeps sounds, trails and twitches.
struct Grove {
    l: TestLevel,
    creaking: Option<[f64; 3]>,
    /// Type of the entity with the uuid of that creaking.
    kind: &'static str,
    sounds: Vec<(String, [f64; 3], f32)>,
    trails: Vec<i32>,
    twitches: Vec<(i32, Option<i32>, bool)>,
    day: bool,
    persistent: bool,
    /// Feet of the player.
    player: Option<[f64; 3]>,
    /// Where hearts asked for a creaking.
    risen: Vec<[f64; 3]>,
    discarded: Vec<i32>,
}

impl Level for Grove {
    fn block(&self, pos: Pos) -> u32 {
        self.l.block(pos)
    }
    fn write(&mut self, pos: Pos, state: u32) -> Option<u32> {
        self.l.write(pos, state)
    }
    fn is_loaded(&self, pos: Pos) -> bool {
        self.l.is_loaded(pos)
    }
    fn block_entity(&self, pos: Pos) -> Option<&BlockEntity> {
        self.l.block_entity(pos)
    }
    fn block_entity_mut(&mut self, pos: Pos) -> Option<&mut BlockEntity> {
        self.l.block_entity_mut(pos)
    }
    fn set_block_entity(&mut self, pos: Pos, be: BlockEntity) {
        self.l.set_block_entity(pos, be)
    }
    fn remove_block_entity(&mut self, pos: Pos) -> Option<BlockEntity> {
        self.l.remove_block_entity(pos)
    }
    fn game_time(&self) -> i64 {
        self.l.game_time()
    }
    fn next_int(&mut self, bound: i32) -> i32 {
        self.l.next_int(bound)
    }
    fn next_float(&mut self) -> f32 {
        self.l.next_float()
    }
    fn next_double(&mut self) -> f64 {
        self.l.next_double()
    }
    fn schedule_tick(&mut self, pos: Pos, block: u32, delay: i32, priority: i8) {
        self.l.schedule_tick(pos, block, delay, priority)
    }
    fn schedule_fluid_tick(&mut self, pos: Pos, fluid: u32, delay: i32) {
        self.l.schedule_fluid_tick(pos, fluid, delay)
    }
    fn has_scheduled_tick(&self, pos: Pos, block: u32) -> bool {
        self.l.has_scheduled_tick(pos, block)
    }
    fn level_event(&mut self, event: i32, pos: Pos, data: i32) {
        self.l.level_event(event, pos, data)
    }
    fn block_event(&mut self, pos: Pos, block: u32, b0: u8, b1: u8) {
        self.l.block_event(pos, block, b0, b1)
    }
    fn sound(&mut self, pos: [f64; 3], sound: &str, volume: f32, _pitch: f32) {
        self.sounds.push((sound.to_owned(), pos, volume));
    }
    fn spawn_item(&mut self, pos: [f64; 3], item: ItemStack) {
        self.l.spawn_item(pos, item)
    }
    fn spawn_entity(&mut self, kind: &str, pos: [f64; 3], data: Compound) {
        self.l.spawn_entity(kind, pos, data)
    }
    fn place_feature(&mut self, feature: &str, pos: Pos) -> bool {
        self.l.place_feature(feature, pos)
    }
    fn raw_brightness(&self, pos: Pos) -> i32 {
        self.l.raw_brightness(pos)
    }
    fn is_raining_at(&self, pos: Pos) -> bool {
        self.l.is_raining_at(pos)
    }
    fn game_event(&mut self, _e: Emission) {}
    fn day_time(&self) -> i64 {
        if self.day { 6000 } else { 18000 }
    }
    fn entities_in_box(&self, min: [f64; 3], max: [f64; 3]) -> Vec<EntityRef> {
        let inside = |p: &[f64; 3]| (0..3).all(|i| p[i] >= min[i] && p[i] <= max[i]);
        let player = self.player.filter(inside).map(|pos| EntityRef {
            id: 7,
            kind: "minecraft:player".into(),
            pos,
            living: true,
            spectator: false,
            ignores_triggers: false,
            on_ground: true,
        });
        player.into_iter().collect()
    }
    fn tracked_entity(&self, id: i32, uuid: u128) -> Option<TrackedEntity> {
        let found = self.find_uuids(&[uuid]).pop().flatten();
        found.filter(|e| e.id == id)
    }
    fn find_uuids(&self, uuids: &[u128]) -> Vec<Option<TrackedEntity>> {
        let find = |uuid: &u128| {
            self.creaking
                .filter(|_| *uuid == UUID)
                .map(|pos| TrackedEntity {
                    id: CREAKING,
                    kind: self.kind.into(),
                    pos,
                    alive: true,
                    persistent: self.persistent,
                })
        };
        uuids.iter().map(find).collect()
    }
    fn spawn_creaking(&mut self, at: [f64; 3], _heart: Pos) -> Option<(i32, u128)> {
        self.risen.push(at);
        self.creaking = Some(at);
        Some((CREAKING, UUID))
    }
    fn discard_entity(&mut self, id: i32, _why: magnetite_entity::Gone) {
        self.discarded.push(id);
        self.creaking = None;
    }
    fn rule(&self, name: &str) -> i32 {
        self.l.rule(name)
    }
    fn particles(&mut self, particle: Particle, _pos: [f64; 3], _c: i32, _s: [f32; 3], _v: f32) {
        if let ParticleOptions::Trail { color, .. } = particle.options {
            self.trails.push(color);
        }
    }
    fn creaking_twitch(&mut self, id: i32, player: Option<i32>, explosion: bool) {
        self.twitches.push((id, player, explosion));
    }
    fn player_facts(&self, _id: i32) -> Option<PlayerFacts> {
        Some(PlayerFacts {
            uuid: 9,
            creative: false,
            spectator: false,
            eye: self.player.map_or([0.0; 3], |p| [p[0], p[1] + 1.62, p[2]]),
            trial_omen: false,
            bad_omen: None,
        })
    }
}

// An awake heart guarded by a creaking ten blocks away.
fn grove() -> Grove {
    let mut l = TestLevel::new();
    let heart = with(
        with(
            crate::state::default_of("minecraft:creaking_heart"),
            "creaking_heart_state",
            "awake",
        ),
        "natural",
        "true",
    );
    l.put_state(HEART, heart);
    l.put([0, 4, 0], "minecraft:pale_oak_log");
    l.put([0, 6, 0], "minecraft:pale_oak_log");
    let mut be = BlockEntity::new("minecraft:creaking_heart");
    be.data
        .insert("creaking".into(), Tag::IntArray(vec![0, 0, 0, UUID as i32]));
    l.set_block_entity(HEART, be);
    Grove {
        l,
        creaking: Some([10.5, 1.0, 0.5]),
        kind: "minecraft:creaking",
        sounds: Vec::new(),
        trails: Vec::new(),
        twitches: Vec::new(),
        day: false,
        persistent: false,
        player: None,
        risen: Vec::new(),
        discarded: Vec::new(),
    }
}

// Ticks the heart for a while.
fn pass(g: &mut Grove, ticks: i32) {
    for _ in 0..ticks {
        g.l.time += 1;
        tick_creaking_heart(g, HEART);
    }
}

fn bound(g: &Grove) -> bool {
    g.block_entity(HEART)
        .is_some_and(|b| b.data.contains_key("creaking"))
}

fn mood(g: &Grove) -> Option<&'static str> {
    prop(g.block(HEART), "creaking_heart_state")
}

fn hurt_calls(g: &Grove) -> Vec<([f64; 3], f32)> {
    g.sounds
        .iter()
        .filter(|(s, ..)| s == "minecraft:block.creaking_heart.hurt")
        .map(|(_, p, v)| (*p, *v))
        .collect()
}

#[test]
fn a_hit_creaking_makes_its_heart_call_ten_times_from_creaking_to_heart() {
    let mut g = grove();
    creaking_hurt(&mut g, HEART);
    assert_eq!(
        g.trails.len(),
        20 + 2,
        "twenty gray trails, then one each way"
    );
    let resin = g
        .sounds
        .iter()
        .filter(|(s, ..)| s == "minecraft:block.resin.place")
        .count();
    assert!((2..=3).contains(&resin), "an awake heart grows resin");
    assert_eq!(hurt_calls(&g).len(), 1, "the first call goes out at once");
    // A second hit while the heart still calls changes nothing.
    creaking_hurt(&mut g, HEART);
    assert_eq!(hurt_calls(&g).len(), 1);
    for _ in 0..120 {
        tick_creaking_heart(&mut g, HEART);
    }
    let calls = hurt_calls(&g);
    assert_eq!(calls.len(), 10, "one call every ten ticks for five seconds");
    let (first, loud) = calls[0];
    let (last, soft) = calls[9];
    assert_eq!(loud, 1.0);
    assert_eq!(soft, 0.55);
    assert!(
        first[0] > last[0],
        "the call moves from the creaking toward the heart"
    );
    assert_eq!(
        first,
        [8.5, 2.5, 0.5],
        "a fifth of the way from the creaking"
    );
    let orange = g.trails.iter().filter(|&&c| c == CREAKING_ORANGE).count();
    assert_eq!(orange, 50, "trails toward the creaking for the first half");
    let be = g.block_entity(HEART).expect("heart entity");
    assert!(
        !be.data.contains_key(HURT_CALL),
        "the call data is gone once done"
    );
}

#[test]
fn a_heart_without_its_creaking_stays_quiet() {
    let mut g = grove();
    g.creaking = None;
    creaking_hurt(&mut g, HEART);
    assert!(g.sounds.is_empty() && g.trails.is_empty());
}

#[test]
fn breaking_the_heart_makes_its_creaking_twitch() {
    let mut g = grove();
    let state = g.block(HEART);
    CreakingHeart.player_will_destroy(&mut g, state, HEART, 7, false);
    assert_eq!(g.twitches, vec![(CREAKING, Some(7), false)]);
    assert!(
        !g.block_entity(HEART)
            .is_some_and(|b| b.data.contains_key("creaking")),
        "the heart forgot its creaking"
    );
    let orbs =
        g.l.spawned
            .iter()
            .filter(|(k, ..)| k == "minecraft:experience_orb")
            .count();
    assert!(orbs > 0, "a natural heart drops experience");
    let mut g = grove();
    heart_exploded(&mut g, HEART, None);
    assert_eq!(g.twitches, vec![(CREAKING, None, true)]);
    let mut g = grove();
    remove_protector(&mut g, HEART);
    assert!(g.twitches.is_empty(), "without a cause it crumbles at once");
}

#[test]
fn a_heart_looks_at_its_creaking_every_so_often() {
    let mut g = grove();
    pass(&mut g, 1);
    g.day = true;
    pass(&mut g, 21);
    assert!(bound(&g), "no look for twenty two ticks");
    assert_eq!(mood(&g), Some("awake"));
    pass(&mut g, 5);
    assert_eq!(mood(&g), Some("dormant"));
    assert_eq!(g.discarded, [CREAKING], "it crumbles when the day comes");
    assert!(!bound(&g));
}

#[test]
fn a_heart_leaves_other_entities_alone() {
    for known in [false, true] {
        let mut g = grove();
        g.kind = "minecraft:villager";
        g.day = true;
        if known {
            keep(&mut g, HEART, CREAKING_ID, i64::from(CREAKING));
        }
        pass(&mut g, 60);
        remove_protector(&mut g, HEART);
        heart_exploded(&mut g, HEART, None);
        assert!(g.discarded.is_empty() && g.twitches.is_empty());
    }
}

#[test]
fn a_creaking_that_stays_keeps_guarding_by_day() {
    let mut g = grove();
    g.day = true;
    g.persistent = true;
    pass(&mut g, 60);
    assert!(g.discarded.is_empty() && bound(&g));
    // Too far from its heart it crumbles anyway.
    g.creaking = Some([35.0, 5.0, 0.5]);
    pass(&mut g, 30);
    assert_eq!(g.discarded, [CREAKING]);
}

#[test]
fn a_creaking_around_a_player_crumbles_after_five_looks() {
    let mut g = grove();
    let feet = [10.5, 1.0, 0.5];
    g.player = Some(feet);
    pass(&mut g, 4 * 22);
    assert!(g.discarded.is_empty());
    pass(&mut g, 40);
    assert_eq!(g.discarded, [CREAKING]);
    // A step aside starts the count again.
    let mut g = grove();
    for _ in 0..6 {
        g.player = Some(feet);
        pass(&mut g, 60);
        g.player = Some([12.5, 1.0, 0.5]);
        pass(&mut g, 30);
    }
    assert!(g.discarded.is_empty());
}

#[test]
fn a_heart_forgets_a_creaking_that_is_gone() {
    let mut g = grove();
    pass(&mut g, 1);
    g.creaking = None;
    pass(&mut g, 30);
    assert!(bound(&g), "it waits for the creaking");
    pass(&mut g, 1);
    assert!(!bound(&g));
}

#[test]
fn comparators_read_how_near_the_creaking_is() {
    let mut g = grove();
    let signal = |g: &Grove| CreakingHeart.analog_output(g, g.block(HEART), HEART);
    assert_eq!(signal(&g), Some(0), "nothing was measured yet");
    pass(&mut g, 1);
    // Ten blocks of thirty two.
    assert_eq!(signal(&g), Some(10));
    g.creaking = Some([0.5, 5.0, 0.5]);
    pass(&mut g, 1);
    assert_eq!(signal(&g), Some(15));
    g.creaking = None;
    pass(&mut g, 1);
    assert_eq!(signal(&g), Some(0));
}

#[test]
fn a_lonely_heart_calls_a_creaking_for_a_player_at_night() {
    let lonely = || {
        let mut g = grove();
        g.creaking = None;
        set_creaking(&mut g, HEART, None);
        g.player = Some([20.0, 1.0, 0.0]);
        g
    };
    let mut g = lonely();
    pass(&mut g, 1);
    assert_eq!(g.risen.len(), 1);
    let at = g.risen[0];
    assert_eq!(at[1], 1.0, "on top of the ground");
    assert!((at[0] - 0.5).abs() <= 16.0 && (at[2] - 0.5).abs() <= 16.0);
    assert!(bound(&g));
    let cry = "minecraft:block.creaking_heart.spawn";
    assert!(g.sounds.iter().any(|(s, ..)| s == cry));
    for stop in 0..4 {
        let mut g = lonely();
        match stop {
            0 => g.day = true,
            1 => g.player = Some([32.0, 5.0, 0.0]),
            2 => drop(g.l.rules.insert("difficulty".into(), 0)),
            _ => drop(g.l.rules.insert("spawn_monsters".into(), 0)),
        }
        pass(&mut g, 60);
        assert!(g.risen.is_empty(), "case {stop}");
    }
    // Leaves and low ceilings leave no room.
    let mut g = lonely();
    g.l.fill([-20, 1, -20], [20, 1, 20], "minecraft:oak_leaves");
    pass(&mut g, 60);
    assert!(g.risen.is_empty());
}
