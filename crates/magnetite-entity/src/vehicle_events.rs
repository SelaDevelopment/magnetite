// Vehicle and hanging entity events through the plugin hooks.

use crate::entity::{DamageSource, Entity};
use crate::fresh::{self, Fresh};
use crate::plugin_hooks::{self as hooks, Payload, ids};
use magnetite_protocol::types::ItemStack;

/// Sub kinds of the vehicle event.
pub mod sub {
    /// A boat or minecart enters the world.
    pub const CREATE: i32 = 0;
    /// A vehicle breaks.
    pub const DESTROY: i32 = 1;
    /// An entity gets on.
    pub const ENTER: i32 = 2;
    /// A rider gets off.
    pub const EXIT: i32 = 3;
    /// A vehicle takes damage.
    pub const DAMAGE: i32 = 4;
    /// A vehicle touches another entity.
    pub const COLLISION: i32 = 5;
}

/// Type key sent for an attacker of unknown type. It only matters once the entity is gone.
pub const UNKNOWN_KIND: &str = "minecraft:marker";

/// An entity an event names.
#[derive(Debug, Clone, Copy)]
pub struct Ref<'a> {
    /// Network id.
    pub id: i32,
    /// Entity type key.
    pub kind: &'a str,
    /// Feet position.
    pub pos: [f64; 3],
}

impl Ref<'static> {
    /// An entity plugins are asked about before it spawns.
    pub fn named(n: crate::projectile_hooks::Named<'static>) -> Self {
        Self {
            id: n.id,
            kind: n.kind,
            pos: n.pos.to_array(),
        }
    }

    /// The reference of an entity.
    pub fn of<P>(e: &Entity<P>) -> Self {
        Self {
            id: e.id,
            kind: e.kind.name,
            pos: e.pos.to_array(),
        }
    }
}

fn put(p: &mut Payload, r: Option<Ref<'_>>) {
    match r {
        Some(r) => p.entity(r.id, r.kind, r.pos),
        None => p.entity(-1, "", [0.0; 3]),
    };
}

/// The entity behind a damage source. A player hit or shot names the player.
pub fn attacker(src: &DamageSource) -> Option<Ref<'static>> {
    let id = src.attacker?;
    let player = src.by_player && !src.is("minecraft:is_explosion");
    if let Some(r) = known(id) {
        return Some(r);
    }
    Some(Ref {
        id,
        kind: if player {
            "minecraft:player"
        } else {
            UNKNOWN_KIND
        },
        pos: src.source_pos.map_or([0.0; 3], |p| p.to_array()),
    })
}

// What a vehicle event names as the attacker.
fn dealer(src: &DamageSource) -> Option<Ref<'static>> {
    let id = src.note.entity.or(src.direct)?;
    Some(known(id).unwrap_or_else(|| Ref {
        id,
        kind: UNKNOWN_KIND,
        pos: src.source_pos.map_or([0.0; 3], |p| p.to_array()),
    }))
}

// An entity behind the hit that runs.
fn known(id: i32) -> Option<Ref<'static>> {
    let (id, kind, pos) = crate::dealers::dealer(id)?;
    Some(Ref { id, kind, pos })
}

/// True when a plugin listens to events of vehicles or hanging entities here.
pub fn listening() -> bool {
    hooks::listening(ids::VEHICLE) || hooks::listening(ids::HANGING)
}

fn vehicle(kind: i32, v: Ref<'_>, rest: impl FnOnce(&mut Payload)) -> Option<hooks::Answer> {
    hooks::fire(ids::VEHICLE, |p| {
        p.int(kind);
        put(p, Some(v));
        rest(p);
    })
}

// A boat or minecart about to enter the world. True when a listener cancelled it.
fn create(v: Ref<'_>) -> bool {
    vehicle(sub::CREATE, v, |_| {}).is_some_and(|a| a.cancelled())
}

/// Asks plugins about a vehicle that is about to spawn. None when it does not.
pub fn create_fresh(mut e: Fresh) -> Option<Fresh> {
    e.birth.asked = true;
    if !listening() {
        return Some(e);
    }
    let (e, denied) = fresh::show(None, e, |v| create(Ref::named(v)))?;
    (!denied).then_some(e)
}

/// A vehicle about to break. True when a listener cancelled it.
pub fn destroy(v: Ref<'_>, src: &DamageSource) -> bool {
    vehicle(sub::DESTROY, v, |p| {
        put(p, dealer(src).or_else(|| attacker(src)));
        p.str(src.type_name());
    })
    .is_some_and(|a| a.cancelled())
}

/// A vehicle about to take damage. None when cancelled.
pub fn damage(v: Ref<'_>, src: &DamageSource, amount: f32) -> Option<f32> {
    let Some(mut a) = vehicle(sub::DAMAGE, v, |p| {
        put(p, dealer(src).or_else(|| attacker(src)));
        p.str(src.type_name()).double(f64::from(amount));
    }) else {
        return Some(amount);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.double().map_or(amount, |d| d as f32))
}

/// An entity about to get on a vehicle. True when a listener cancelled it.
pub fn enter(v: Ref<'_>, rider: Ref<'_>) -> bool {
    vehicle(sub::ENTER, v, |p| put(p, Some(rider))).is_some_and(|a| a.cancelled())
}

/// A rider about to get off. True when a listener cancelled it and it may be cancelled.
pub fn exit(v: Ref<'_>, rider: Ref<'_>, cancellable: bool) -> bool {
    let cancelled = vehicle(sub::EXIT, v, |p| {
        put(p, Some(rider));
        p.int(i32::from(cancellable));
    })
    .is_some_and(|a| a.cancelled());
    cancelled && cancellable
}

/// What collision listeners decided.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Collision {
    /// The event was cancelled.
    pub cancelled: bool,
    /// The push between the two is cancelled.
    pub no_push: bool,
    /// Picking the entity up as a passenger is cancelled.
    pub no_pickup: bool,
}

/// Result flag of a collision.
const NO_PUSH: u8 = 2;
/// Result flag of a collision.
const NO_PICKUP: u8 = 4;

/// A vehicle touching another entity.
pub fn collision(v: Ref<'_>, other: Ref<'_>) -> Collision {
    let Some(a) = vehicle(sub::COLLISION, v, |p| put(p, Some(other))) else {
        return Collision::default();
    };
    Collision {
        cancelled: a.cancelled(),
        no_push: a.cancelled() || a.has(NO_PUSH),
        no_pickup: a.cancelled() || a.has(NO_PICKUP),
    }
}

/// A position with yaw and pitch.
pub type Spot = [f64; 5];

/// The spot of an entity.
pub fn spot<P>(e: &Entity<P>) -> Spot {
    [
        e.pos.x,
        e.pos.y,
        e.pos.z,
        f64::from(e.yaw),
        f64::from(e.pitch),
    ]
}

/// True when a plugin listens to vehicle moves here.
pub fn moves_listened() -> bool {
    hooks::listening(ids::VEHICLE_MOVE)
}

/// Queues a vehicle move for the batch of the tick.
pub fn moved(v: Ref<'_>, from: Spot, to: Spot) {
    if from == to {
        return;
    }
    hooks::queue(ids::VEHICLE_MOVE, |p| {
        put(p, Some(v));
        for f in from.into_iter().chain(to) {
            p.double(f);
        }
    });
}

/// Sub kinds of the hanging event.
pub mod hanging_sub {
    /// A player hangs a painting or item frame.
    pub const PLACE: i32 = 0;
    /// A hanging entity breaks.
    pub const BREAK: i32 = 1;
}

/// Why a hanging entity breaks.
pub mod remove_cause {
    /// An entity broke it.
    pub const ENTITY: &str = "ENTITY";
    /// An explosion broke it.
    pub const EXPLOSION: &str = "EXPLOSION";
    /// A block took its place.
    pub const OBSTRUCTION: &str = "OBSTRUCTION";
    /// The block it hangs on is gone.
    pub const PHYSICS: &str = "PHYSICS";
    /// Anything else.
    pub const DEFAULT: &str = "DEFAULT";
}

/// A player about to hang a painting or item frame on a block face. True when cancelled.
pub fn hanging_place(
    h: Ref<'_>,
    player: i32,
    block: [i32; 3],
    face: u8,
    hand: u8,
    item: &ItemStack,
) -> bool {
    hooks::cancelled(ids::HANGING, |p| {
        p.int(hanging_sub::PLACE);
        put(p, Some(h));
        p.int(player)
            .pos(block)
            .int(i32::from(face))
            .int(i32::from(hand))
            .item(item);
    })
}

/// Asks plugins about a hanging entity a player places. None when it stays an item.
pub fn hang_fresh(
    e: Fresh,
    player: i32,
    block: [i32; 3],
    face: u8,
    hand: u8,
    item: &ItemStack,
) -> Option<Fresh> {
    if !hooks::listening(ids::HANGING) {
        return Some(e);
    }
    let (e, denied) = fresh::show(None, e, |h| {
        hanging_place(Ref::named(h), player, block, face, hand, item)
    })?;
    (!denied).then_some(e)
}

/// A hanging entity about to break. True when cancelled.
pub fn hanging_break(h: Ref<'_>, cause: &str, remover: Option<Ref<'_>>, damage: &str) -> bool {
    hooks::cancelled(ids::HANGING, |p| {
        p.int(hanging_sub::BREAK);
        put(p, Some(h));
        p.str(cause);
        put(p, remover);
        p.str(damage);
    })
}

/// True when a plugin listens to hanging entities that break here.
pub fn listening_break() -> bool {
    hooks::listening(ids::HANGING) || hooks::listening(ids::ENTITY_BREAK)
}

/// Asks both events of a hanging entity that breaks. True when cancelled.
pub fn fixture_break(h: Ref<'_>, cause: &str, remover: Option<Ref<'_>>, damage: &str) -> bool {
    let kept = hanging_break(h, cause, remover, damage);
    let Some(a) = hooks::fire(ids::ENTITY_BREAK, |p| {
        put(p, Some(h));
        p.str(cause);
        put(p, remover);
        p.str(damage).int(i32::from(kept));
    }) else {
        return kept;
    };
    // An empty answer leaves the cancel as it was.
    if a.is_empty() { kept } else { a.cancelled() }
}

/// A hanging entity damaged by a source. True when a listener kept it.
pub fn hanging_hurt(h: Ref<'_>, src: &DamageSource) -> bool {
    if !listening_break() {
        return false;
    }
    let explosion = src.is("minecraft:is_explosion");
    let remover = src.direct_entity().map(|id| {
        known(id).unwrap_or_else(|| Ref {
            id,
            kind: UNKNOWN_KIND,
            pos: src.source_pos.map_or([0.0; 3], |p| p.to_array()),
        })
    });
    let cause = match (remover.is_some(), explosion) {
        (_, true) => remove_cause::EXPLOSION,
        (true, false) => remove_cause::ENTITY,
        (false, false) => remove_cause::DEFAULT,
    };
    fixture_break(h, cause, remover, src.type_name())
}

/// What a player does to an item frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameChange {
    /// Puts an item in.
    Place = 0,
    /// Takes the item out.
    Remove = 1,
    /// Turns the item.
    Rotate = 2,
}

/// Result flag of a frame change.
const OTHER_ITEM: u8 = 2;

/// A player changing an item frame. None when cancelled.
pub fn frame_change(
    frame: Ref<'_>,
    player: i32,
    change: FrameChange,
    item: ItemStack,
) -> Option<ItemStack> {
    let Some(mut a) = hooks::fire(ids::ITEM_FRAME, |p| {
        put(p, Some(frame));
        p.int(player).int(change as i32).item(&item);
    }) else {
        return Some(item);
    };
    if a.cancelled() {
        return None;
    }
    Some(if a.has(OTHER_ITEM) {
        a.item().unwrap_or(item)
    } else {
        item
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_hooks::{CANCELLED, fake};
    use magnetite_data::registries::ITEM;

    fn boat() -> Ref<'static> {
        Ref {
            id: 5,
            kind: "minecraft:oak_boat",
            pos: [1.0, 2.0, 3.0],
        }
    }

    #[test]
    fn damage_reads_the_changed_amount_and_cancel() {
        fake::listen();
        let src = DamageSource::player_attack(9, crate::Vec3::new(0.0, 0.0, 0.0));
        fake::answer_with(ids::VEHICLE, 0, |p| {
            p.double(2.5);
        });
        assert_eq!(damage(boat(), &src, 1.0), Some(2.5));
        let fired = fake::fired();
        let mut r = fake::read(&fired[0].1);
        assert_eq!(r.int(), Some(sub::DAMAGE));
        assert_eq!(r.int(), Some(5));
        assert_eq!(r.str().as_deref(), Some("minecraft:oak_boat"));
        for want in [1.0, 2.0, 3.0] {
            assert_eq!(r.double(), Some(want));
        }
        assert_eq!(r.int(), Some(9));
        assert_eq!(r.str().as_deref(), Some("minecraft:player"));
        for _ in 0..3 {
            r.double();
        }
        assert_eq!(r.str().as_deref(), Some("minecraft:player_attack"));
        assert_eq!(r.double(), Some(1.0));
        fake::answer(ids::VEHICLE, vec![CANCELLED]);
        assert_eq!(damage(boat(), &src, 1.0), None);
        assert!(destroy(boat(), &src));
        fake::clear_answers();
        fake::fired();
    }

    #[test]
    fn a_hit_names_the_entity_behind_it() {
        fake::listen();
        let src = DamageSource::named("lightning_bolt").shown_as(31);
        let bolt = (31, "minecraft:lightning_bolt", [4.0, 5.0, 6.0]);
        crate::dealers::with_dealers(vec![bolt], || damage(boat(), &src, 5.0));
        damage(boat(), &src, 5.0);
        let kinds: Vec<_> = fake::fired()
            .iter()
            .map(|(_, p)| {
                let mut r = fake::read(p);
                for _ in 0..2 {
                    r.int();
                }
                r.str();
                for _ in 0..3 {
                    r.double();
                }
                (r.int(), r.str())
            })
            .collect();
        assert_eq!(
            kinds[0],
            (Some(31), Some("minecraft:lightning_bolt".into()))
        );
        assert_eq!(kinds[1], (Some(31), Some(UNKNOWN_KIND.into())));
    }

    #[test]
    fn a_cancelled_hit_keeps_the_boat() {
        fake::listen();
        let mut b: Entity<()> = crate::spawned(crate::new_boat(
            11,
            "minecraft:oak_boat",
            crate::Vec3::new(0.0, 64.0, 0.0),
            0.0,
            crate::Rng::new(1),
        ));
        let src = DamageSource::player_attack(9, crate::Vec3::new(0.0, 64.0, 0.0));
        let mut fx = Vec::new();
        fake::answer(ids::VEHICLE, vec![CANCELLED]);
        assert!(!b.hurt(&src, 100.0, 0, &mut fx));
        assert!(!b.removed);
        let fired = fake::fired();
        assert_eq!(fired.len(), 1, "a cancelled hit never asks about the break");
        fake::clear_answers();
        assert!(b.hurt(&src, 100.0, 0, &mut fx));
        assert!(b.removed);
        let fired = fake::fired();
        let of = |kind: u16| fired.iter().filter(move |f| f.0 == kind);
        let subs: Vec<i32> = of(ids::VEHICLE)
            .filter_map(|(_, p)| fake::read(p).int())
            .collect();
        assert_eq!(subs, [sub::DAMAGE, sub::DESTROY]);
        assert_eq!(of(ids::MOB_ITEM).count(), 1, "the drop of the boat");
    }

    #[test]
    fn frame_changes_can_be_cancelled_or_get_another_item() {
        let stack = |name| ItemStack::new(ITEM.id(name).unwrap() as i32, 1);
        let (map, clock) = (stack("map"), stack("clock"));
        let place = || frame_change(boat(), 7, FrameChange::Place, map.clone());
        assert_eq!(place(), Some(map.clone()), "nobody listens");
        fake::listen();
        fake::answer(ids::ITEM_FRAME, vec![CANCELLED]);
        assert_eq!(place(), None);
        fake::answer_with(ids::ITEM_FRAME, OTHER_ITEM, |p| {
            p.item(&clock);
        });
        assert_eq!(place(), Some(clock.clone()));
        fake::clear_answers();
    }

    #[test]
    fn exit_cancel_only_counts_when_cancellable() {
        fake::listen();
        fake::answer(ids::VEHICLE, vec![CANCELLED]);
        let rider = Ref {
            id: 7,
            kind: "minecraft:player",
            pos: [0.0; 3],
        };
        assert!(exit(boat(), rider, true));
        assert!(!exit(boat(), rider, false));
        assert!(enter(boat(), rider));
        fake::answer(ids::VEHICLE, vec![4]);
        let c = collision(boat(), rider);
        assert!(!c.cancelled && !c.no_push && c.no_pickup);
        fake::clear_answers();
        fake::fired();
    }

    #[test]
    fn moves_queue_only_when_the_spot_changed() {
        fake::listen();
        let at = [1.0, 2.0, 3.0, 90.0, 0.0];
        moved(boat(), at, at);
        assert!(fake::queued().is_empty());
        moved(boat(), at, [1.5, 2.0, 3.0, 90.0, 0.0]);
        let q = fake::queued();
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].0, ids::VEHICLE_MOVE);
        let mut r = fake::read(&q[0].1);
        assert_eq!(r.int(), Some(5));
        r.str();
        for _ in 0..3 {
            r.double();
        }
        let from: Vec<f64> = (0..5).filter_map(|_| r.double()).collect();
        let to: Vec<f64> = (0..5).filter_map(|_| r.double()).collect();
        assert_eq!(from, at);
        assert_eq!(to, [1.5, 2.0, 3.0, 90.0, 0.0]);
    }

    #[test]
    fn hanging_breaks_name_their_cause() {
        fake::listen();
        fake::answer(ids::HANGING, vec![CANCELLED]);
        let frame = Ref {
            id: 3,
            kind: "minecraft:item_frame",
            pos: [0.5, 64.0, 0.5],
        };
        let blast = DamageSource::named("minecraft:explosion");
        assert!(hanging_hurt(frame, &blast));
        let fired = fake::fired();
        let mut r = fake::read(&fired[0].1);
        assert_eq!(r.int(), Some(hanging_sub::BREAK));
        r.int();
        r.str();
        for _ in 0..3 {
            r.double();
        }
        assert_eq!(r.str().as_deref(), Some(remove_cause::EXPLOSION));
        assert_eq!(r.int(), Some(-1));
        assert_eq!(r.str().as_deref(), Some(""));
        for _ in 0..3 {
            r.double();
        }
        assert_eq!(r.str().as_deref(), Some("minecraft:explosion"));
        assert!(hanging_place(
            frame,
            7,
            [0, 64, 1],
            2,
            0,
            &ItemStack::empty()
        ));
        let fired = fake::fired();
        let mut r = fake::read(&fired[0].1);
        assert_eq!(r.int(), Some(hanging_sub::PLACE));
        fake::clear_answers();
    }
}
