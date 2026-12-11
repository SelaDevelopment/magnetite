// Unit tests of the twitching death of a creaking whose heart broke.

use crate::entity::{DamageSource, Effect, Entity, Level, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_data::entity_data::creaking;
use magnetite_protocol::packets::play::{EntityEvent, LevelParticles, Sound};
use magnetite_protocol::types::{Holder, MetaValue, ParticleOptions};
use magnetite_protocol::{Decode, Packet, read_varint};
use std::cell::Cell;

struct World {
    blocks: TestWorld,
    now: Cell<u64>,
}

impl BlockView for World {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for World {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
}

fn creaking(home: bool) -> Entity<()> {
    let kind = magnetite_data::entities::by_name("creaking").unwrap();
    let mut e = spawned(new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(9)).unwrap());
    e.on_ground = true;
    if home {
        e.set_creaking_home([4, 0, 4]);
    }
    e
}

fn sounds(fx: &[Effect]) -> Vec<String> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Sound { packet, .. } => {
                let mut b = &packet[..];
                let id = read_varint(&mut b).ok()?;
                (id == Sound::ID).then_some(())?;
                match Sound::decode(&mut b).ok()?.sound {
                    Holder::Reference(id) => magnetite_data::registries::SOUND_EVENT
                        .name(id as u32)
                        .map(str::to_owned),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect()
}

// Counts of the crumble particle bursts as block state and count.
fn crumbles(fx: &[Effect]) -> Vec<(i32, i32)> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Sound { packet, .. } => {
                let mut b = &packet[..];
                let id = read_varint(&mut b).ok()?;
                (id == LevelParticles::ID).then_some(())?;
                let p = LevelParticles::decode(&mut b).ok()?;
                match p.particle.options {
                    ParticleOptions::BlockState(s) => Some((s, p.count)),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect()
}

fn has_event(fx: &[Effect], id: i32, event: i8) -> bool {
    let want = EntityEvent {
        entity_id: id,
        event,
    }
    .to_bytes();
    fx.iter()
        .any(|f| matches!(f, Effect::Tracking { packet, .. } if **packet == want))
}

#[test]
fn a_creaking_twitches_for_forty_five_ticks_then_crumbles() {
    let w = World {
        blocks: TestWorld::default(),
        now: Cell::new(0),
    };
    let mut e = creaking(true);
    let mut fx = Vec::new();
    let src = DamageSource::player_attack(7, Vec3::ZERO);
    assert!(e.creaking_twitch(&src, &mut fx));
    assert!(e.creaking_tearing_down());
    assert_eq!(
        e.meta.get(creaking::IS_TEARING_DOWN.index),
        Some(&MetaValue::Boolean(true))
    );
    assert!(!e.is_alive());
    assert!(has_event(&fx, 1, 3), "the death event");
    assert!(sounds(&fx).contains(&"minecraft:entity.creaking.twitch".to_owned()));
    assert!(!e.creaking_twitch(&src, &mut fx), "only once");
    fx.clear();
    for t in 1..=45 {
        w.now.set(t);
        e.tick_mob(&w, &mut fx);
        assert!(!e.removed, "still twitching at tick {t}");
    }
    w.now.set(46);
    e.tick_mob(&w, &mut fx);
    assert!(e.removed, "gone after the forty fifth tick");
    assert!(!has_event(&fx, 1, 60), "no death poof, it crumbles");
    assert!(sounds(&fx).contains(&"minecraft:entity.creaking.death".to_owned()));
    let wood = magnetite_data::blocks::default_state("pale_oak_wood").unwrap() as i32;
    let bursts = crumbles(&fx);
    assert!(bursts.contains(&(wood, 100)), "wood bits");
    assert!(
        bursts.iter().any(|&(s, n)| s != wood && n == 10),
        "heart bits"
    );
}

#[test]
fn only_a_heart_bound_creaking_twitches() {
    let mut free = creaking(false);
    let mut fx = Vec::new();
    let src = DamageSource::player_attack(7, Vec3::ZERO);
    assert!(!free.creaking_twitch(&src, &mut fx));
    assert!(free.is_alive());
    let kind = magnetite_data::entities::by_name("zombie").unwrap();
    let mut zombie: Entity<()> = spawned(new_mob(2, kind, Vec3::ZERO, Rng::new(1)).unwrap());
    assert!(!zombie.creaking_twitch(&src, &mut fx));
}
