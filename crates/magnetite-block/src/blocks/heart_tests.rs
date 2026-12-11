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
    sounds: Vec<(String, [f64; 3], f32)>,
    trails: Vec<i32>,
    twitches: Vec<(i32, Option<i32>, bool)>,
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
    fn entity_uuids_in_box(&self, _min: [f64; 3], _max: [f64; 3]) -> Vec<(u128, EntityRef)> {
        self.creaking
            .map(|pos| {
                (
                    UUID,
                    EntityRef {
                        id: CREAKING,
                        kind: "minecraft:creaking".into(),
                        pos,
                        living: true,
                        spectator: false,
                        ignores_triggers: false,
                    },
                )
            })
            .into_iter()
            .collect()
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
            eye: [0.0; 3],
            trial_omen: false,
            bad_omen: None,
        })
    }
}

// An awake heart guarded by a creaking ten blocks away, with pale oak logs around it.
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
        sounds: Vec::new(),
        trails: Vec::new(),
        twitches: Vec::new(),
    }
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
