// Thrown eyes of ender that fly toward a stronghold, like vanilla EyeOfEnder.

use crate::entity::{Effect, Entity, GameOp, Level};
use crate::ext::{Ext, make};
use crate::math::{Rng, Vec3, mth};
use crate::sound::{NEUTRAL, sound_packet};
use magnetite_data::entity_data::eye_of_ender::DATA_ITEM_STACK;
use magnetite_protocol::types::{ItemStack, MetaValue};
use std::convert::Infallible;

/// Ticks an eye flies before it drops or shatters.
const LIFE: i32 = 80;
/// Farthest horizontal distance an eye aims at in one throw.
const TOO_FAR_DISTANCE: f64 = 12.0;
/// Height an eye climbs when the target is too far.
const TOO_FAR_SIGNAL_HEIGHT: f64 = 8.0;

/// State of an eye in flight.
#[derive(Debug, Clone)]
pub struct EyeData {
    /// The eye item, one of it.
    pub item: ItemStack,
    /// Point the eye flies to.
    pub target: Option<Vec3>,
    /// Ticks flown.
    pub life: i32,
    /// Drops as an item at the end instead of shattering.
    pub survive: bool,
}

fn default_item() -> ItemStack {
    let id = magnetite_data::registries::ITEM
        .id("minecraft:ender_eye")
        .unwrap_or(0);
    ItemStack::new(id as i32, 1)
}

/// An eye of ender at a position holding a copy of the thrown item.
pub fn new_eye(id: i32, pos: Vec3, item: &ItemStack, rng: Rng) -> Entity<Infallible> {
    let mut one = if item.is_empty() {
        default_item()
    } else {
        item.clone()
    };
    one.count = 1;
    let data = EyeData {
        item: one.clone(),
        target: None,
        life: 0,
        survive: false,
    };
    let mut e = make(
        "minecraft:eye_of_ender",
        id,
        pos,
        rng,
        Ext::Eye(Box::new(data)),
    );
    e.no_gravity = true;
    e.meta
        .init(DATA_ITEM_STACK.index, MetaValue::ItemStack(one));
    e
}

// Steering toward the target, like vanilla updateDeltaMovement.
fn steer(old: Vec3, pos: Vec3, target: Vec3) -> Vec3 {
    let flat = Vec3::new(target.x - pos.x, 0.0, target.z - pos.z);
    let len = flat.length();
    let old_flat = old.horizontal_distance_sqr().sqrt();
    let mut speed = old_flat + 0.0025 * (len - old_flat);
    let mut y = old.y;
    if len < 1.0 {
        speed *= 0.8;
        y *= 0.8;
    }
    let wanted = if pos.y - old.y < target.y { 1.0 } else { -1.0 };
    flat * (speed / len) + Vec3::new(0.0, y + (wanted - y) * 0.015, 0.0)
}

impl<P> Entity<P> {
    /// Aims an eye at a structure position, like vanilla signalTo.
    pub fn signal_eye(&mut self, target: Vec3) {
        let pos = self.pos;
        let d = target - pos;
        let flat = d.horizontal_distance_sqr().sqrt();
        let aim = if flat > TOO_FAR_DISTANCE {
            pos + Vec3::new(
                d.x / flat * TOO_FAR_DISTANCE,
                TOO_FAR_SIGNAL_HEIGHT,
                d.z / flat * TOO_FAR_DISTANCE,
            )
        } else {
            target
        };
        let survive = self.rng.next_int(5) > 0;
        if let Some(Ext::Eye(d)) = self.ext_mut() {
            d.target = Some(aim);
            d.life = 0;
            d.survive = survive;
        }
    }

    /// One tick of an eye of ender.
    pub(crate) fn tick_eye(&mut self, _level: &impl Level, d: &mut EyeData, fx: &mut Vec<Effect>) {
        self.old_pos = self.pos;
        let next = self.pos + self.vel;
        if let Some(t) = d.target {
            self.vel = steer(self.vel, next, t);
        }
        self.pos = next;
        self.needs_sync = true;
        d.life += 1;
        if d.life <= LIFE {
            return;
        }
        let seed = self.rng.next_long();
        if let Some(packet) = sound_packet(
            "minecraft:entity.ender_eye.death",
            NEUTRAL,
            self.pos,
            1.0,
            1.0,
            seed,
        ) {
            fx.push(Effect::Sound {
                pos: self.pos,
                packet,
            });
        }
        self.remove(fx);
        if d.survive {
            let drop = crate::item::new_item(
                0,
                self.pos,
                d.item.clone(),
                None,
                0,
                crate::entity::entity_rng(),
            );
            fx.push(Effect::Spawn(Box::new(drop)));
        } else {
            let p = [
                mth::floor(self.pos.x),
                mth::floor(self.pos.y),
                mth::floor(self.pos.z),
            ];
            fx.push(Effect::Game(GameOp::LevelEvent {
                event: 2003,
                pos: p,
                data: 0,
            }));
        }
    }
}

/// An eye from saved data, which keeps only its item like vanilla.
pub(crate) fn load_eye(id: i32, pos: Vec3, item: Option<ItemStack>) -> Entity<Infallible> {
    new_eye(
        id,
        pos,
        &item.unwrap_or_else(default_item),
        crate::entity::entity_rng(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::spawned;
    use crate::physics::tests::TestWorld;

    struct W(TestWorld);

    impl crate::physics::BlockView for W {
        fn block(&self, x: i32, y: i32, z: i32) -> u32 {
            self.0.block(x, y, z)
        }
    }

    impl Level for W {
        fn tick(&self) -> u64 {
            0
        }
        fn nearest_player(&self, _: Vec3, _: f64) -> Option<crate::entity::NearPlayer> {
            None
        }
        fn player(&self, _: i32) -> Option<crate::entity::NearPlayer> {
            None
        }
    }

    #[test]
    fn eye_climbs_toward_a_far_target_and_ends_after_its_life() {
        let w = W(TestWorld::default());
        let mut e: Entity<()> = spawned(new_eye(
            1,
            Vec3::new(0.5, 64.0, 0.5),
            &default_item(),
            Rng::new(4),
        ));
        e.signal_eye(Vec3::new(1000.0, 0.0, 0.5));
        let aim = match e.ext() {
            Some(Ext::Eye(d)) => d.target.unwrap(),
            _ => panic!("not an eye"),
        };
        assert!((aim.x - 12.5).abs() < 1e-9 && (aim.y - 72.0).abs() < 1e-9);
        let mut fx = Vec::new();
        for _ in 0..LIFE {
            e.tick_thing(&w, &mut fx);
        }
        assert!(!e.removed && e.pos.x > 0.5 && e.pos.y > 64.0, "{:?}", e.pos);
        e.tick_thing(&w, &mut fx);
        assert!(e.removed);
        let dropped = fx.iter().any(|f| matches!(f, Effect::Spawn(_)));
        let shattered = fx
            .iter()
            .any(|f| matches!(f, Effect::Game(GameOp::LevelEvent { event: 2003, .. })));
        assert!(dropped != shattered);
    }
}
