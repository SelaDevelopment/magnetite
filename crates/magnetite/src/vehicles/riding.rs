// Mounting, dismounting and rider positions.

use super::dismount::{Landing, landing};
use crate::game::{Game, GameEntity};
use crate::host::flag;
use crate::view::Outgoing;
use magnetite_entity::Gone;
use magnetite_entity::entity_hooks;
use magnetite_entity::own::method;
use magnetite_entity::vehicle_events::{self, Ref};
use magnetite_entity::{
    BlockView, Ext, LeashSave, Vec3, VehicleOp, entity_rng, mth, new_knot, spawned,
};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::SetPassengers;
use magnetite_protocol::types::VarInt;
use std::sync::Arc;
use std::sync::atomic::Ordering;

pub(super) struct View<'a>(pub(super) &'a dyn magnetite_block::Level);

impl BlockView for View<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.0.block([x, y, z])
    }
}

// Shared read of an entity.
pub(super) fn peek(game: &Game, id: i32) -> Option<&GameEntity> {
    // Safe because the commit phase is single threaded.
    unsafe { game.entities.get_shared(id) }
}

fn sneaking(e: &GameEntity) -> bool {
    e.player()
        .is_some_and(|p| p.host.flags.load(Ordering::Relaxed) & flag::SNEAKING != 0)
}

// Ties an entity to the knot on a fence. The knot is made when it is missing.
fn tie_saved(game: &mut Game, led: i32, fence: [i32; 3]) {
    let Some(dim) = peek(game, led).filter(|e| e.leash.is_none()).map(|e| e.dim) else {
        return;
    };
    let is = |id: &i32| {
        peek(game, *id).is_some_and(|k| {
            let there = k.dim == dim && k.pos.to_array().map(mth::floor) == fence;
            there && matches!(k.ext(), Some(Ext::Knot))
        })
    };
    let found = game.entities.ids().into_iter().find(is);
    let knot = found.unwrap_or_else(|| {
        let id = game.entities.reserve_id();
        game.add_entity(spawned(new_knot(id, fence, entity_rng())));
        id
    });
    if peek(game, knot).is_none() {
        return;
    }
    let mut fx = Vec::new();
    if let Some(e) = game.entities.get_mut(led) {
        e.leash_to(knot, &mut fx);
        e.leash_save = Some(LeashSave::Knot(fence));
    }
    game.apply_effects(fx);
}

/// Applies a riding change.
pub(crate) fn apply(game: &mut Game, op: VehicleOp) {
    match op {
        VehicleOp::Mount {
            passenger,
            vehicle,
            force,
        } => mount(game, passenger, vehicle, force, true),
        VehicleOp::Seat { passenger, vehicle } => mount(game, passenger, vehicle, true, false),
        VehicleOp::Jockey { passenger, chicken } => {
            if let Some(e) = game.entities.get_mut(chicken) {
                e.mark_chicken_jockey();
            }
            mount(game, passenger, chicken, false, false);
        }
        VehicleOp::Dismount { passenger } => {
            dismount(game, passenger);
        }
        VehicleOp::CartPush { this, other } => cart_push(game, this, other),
        VehicleOp::KnotTie { led, fence } => tie_saved(game, led, fence),
        VehicleOp::KnotCheck { knot } => {
            let used = game
                .entities
                .ids()
                .into_iter()
                .any(|i| peek(game, i).is_some_and(|e| e.leash == Some(knot)));
            if !used
                && peek(game, knot)
                    .is_some_and(|k| matches!(k.ext(), Some(magnetite_entity::Ext::Knot)))
            {
                game.remove_entity(knot, Gone::Drop);
            }
        }
        VehicleOp::Command { cart } => crate::command_blocks::perform_cart(game, cart),
        VehicleOp::Spawner { cart } => crate::spawning::mob_spawner::tick_cart(game, cart),
        VehicleOp::Suck { cart } => super::carts::suck(game, cart),
        VehicleOp::Eject { vehicle } => {
            let list = game
                .entities
                .get(vehicle)
                .map(|v| v.passengers.clone())
                .unwrap_or_default();
            for p in list.into_iter().rev() {
                dismount(game, p);
            }
        }
    }
}

// Young piglins climb on the riders of a hoglin.
fn top_of_stack(game: &Game, passenger: i32, vehicle: i32) -> i32 {
    let climbs = peek(game, passenger)
        .is_some_and(|p| p.kind.name == "minecraft:piglin" && p.is_young())
        && peek(game, vehicle).is_some_and(|v| v.kind.name == "minecraft:hoglin");
    if !climbs {
        return vehicle;
    }
    let mut top = vehicle;
    for _ in 0..2 {
        let rider = peek(game, top).and_then(|v| v.passengers.first().copied());
        top = rider.unwrap_or(top);
    }
    top
}

// Plugins hear only of riders that were in the world before.
fn mount(game: &mut Game, passenger: i32, vehicle: i32, force: bool, told: bool) {
    let vehicle = top_of_stack(game, passenger, vehicle);
    if passenger == vehicle {
        return;
    }
    let (Some(p), Some(v)) = (peek(game, passenger), peek(game, vehicle)) else {
        return;
    };
    let (p_vehicle, p_removed, cooldown, p_sneak) =
        (p.vehicle, p.removed, p.boarding_cooldown, sneaking(p));
    let p_player = p.is_player();
    let apart = p.dim != v.dim;
    if apart || p_removed || v.removed || p_vehicle == Some(vehicle) || !v.can_carry() {
        return;
    }
    let refused = || {
        let full = v.carries_only_forced() || !v.takes_rider(&game.settled());
        full || p.rides_only_forced() || cooldown > 0 || p_sneak
    };
    if !force && refused() {
        return;
    }
    // A vehicle cannot ride its own rider.
    let mut cur = v.vehicle;
    while let Some(c) = cur {
        if c == passenger {
            return;
        }
        cur = peek(game, c).and_then(|e| e.vehicle);
    }
    for (id, what, with) in [
        (passenger, method::RIDE, vehicle),
        (vehicle, method::CARRY, passenger),
    ] {
        let asked = game.entities.get_mut(id);
        if asked.is_some_and(|e| !e.own_ride(what, with, force)) {
            return;
        }
    }
    let (Some(p), Some(v)) = (peek(game, passenger), peek(game, vehicle)) else {
        return;
    };
    if told && vehicle_events::enter(Ref::of(v), Ref::of(p)) {
        return;
    }
    if p_vehicle.is_some() && !dismount(game, passenger) {
        return;
    }
    if let Some(p) = game.entities.get_mut(passenger) {
        p.vehicle = Some(vehicle);
    }
    let first = peek(game, vehicle).is_some_and(|v| v.passengers.is_empty());
    if let Some(v) = game.entities.get_mut(vehicle) {
        let first_is_player = v.player_rider;
        if p_player && !first_is_player {
            v.passengers.insert(0, passenger);
            v.player_rider = true;
        } else {
            v.passengers.push(passenger);
        }
    }
    game.ridden.entry(vehicle).or_default();
    crate::mob_gear::ghast_boarded(game, vehicle, first);
    sit(game, passenger, vehicle);
    if told {
        let event = magnetite_entity::gameevent::GameEvent::EntityMount;
        ride_event(game, passenger, vehicle, event);
        for id in everyone_on(game, vehicle) {
            if game.views.contains_key(&id) {
                game.adv_trigger(id, "minecraft:started_riding", Vec::new());
            }
        }
    }
}

// Everyone who rides an entity at any height.
fn everyone_on(game: &Game, vehicle: i32) -> Vec<i32> {
    let mut all = vec![vehicle];
    let mut next = 0;
    while let Some(&id) = all.get(next) {
        all.extend(peek(game, id).iter().flat_map(|v| &v.passengers));
        next += 1;
    }
    all.remove(0);
    all
}

// What changes about somebody who just got on.
fn sit(game: &mut Game, passenger: i32, vehicle: i32) {
    let horse = peek(game, vehicle)
        .filter(|v| v.is_horse())
        .map(|v| (v.head_yaw, v.pitch));
    let mut fx = Vec::new();
    let Some(p) = game.entities.get_mut(passenger) else {
        return;
    };
    crate::player_pose::set_pose(p, magnetite_entity::size::pose::STANDING);
    if p.mob().is_some() {
        if p.kind.name == "minecraft:shulker" {
            p.cling_to_ground();
        }
        if let Some((yaw, pitch)) = horse {
            p.face_with(yaw, pitch);
        }
        if p.leash.is_some()
            && let Some(drop) = entity_hooks::unleash(p, "UNKNOWN", None, true)
        {
            p.unleash(drop, &mut fx);
        }
    }
    game.apply_effects(fx);
}

// Mount and dismount events sit at the vehicle.
fn ride_event(
    game: &mut Game,
    rider: i32,
    vehicle: i32,
    event: magnetite_entity::gameevent::GameEvent,
) {
    let (Some(at), Some(src)) = (
        peek(game, vehicle).map(|v| v.pos.to_array()),
        peek(game, rider).map(crate::gameevents::source_of),
    ) else {
        return;
    };
    game.queue_game_event(magnetite_entity::gameevent::Emission::new(event, at).by(Some(src)));
}

/// Takes a rider off its vehicle and leaves it where it is. False when a plugin keeps it there.
pub(crate) fn unseat(game: &mut Game, passenger: i32) -> bool {
    take_off(game, passenger).is_some()
}

/// Takes a rider off its vehicle and puts it beside the vehicle.
pub(crate) fn dismount(game: &mut Game, passenger: i32) -> bool {
    let Some(at) = take_off(game, passenger) else {
        return false;
    };
    at.is_none_or(|at| settle(game, passenger, at))
}

// Puts a rider that got off in its place.
fn settle(game: &mut Game, passenger: i32, Landing { at, pose }: Landing) -> bool {
    if let Some(pose) = pose
        && let Some(p) = game.entities.get_mut(passenger)
    {
        crate::player_pose::set_pose(p, pose);
    }
    let cause = crate::plugin_events::cause::DISMOUNT;
    let dim = game.dim_of(passenger);
    if !game.views.contains_key(&passenger) {
        if let Some(p) = game.entities.get_mut(passenger) {
            p.pos = at;
        }
    } else if let Some((to, at, rot)) =
        game.teleport_event(passenger, cause, dim, at.to_array(), None)
    {
        if to != dim {
            let name = crate::dimension::name(to);
            return game.teleport_dimension(passenger, name, at, Some(rot));
        }
        if let Some(p) = game.entities.get_mut(passenger) {
            crate::game::teleport(p, at);
        }
    }
    game.rehome(passenger);
    publish(game, passenger);
    true
}

// Cushions rustle when someone stands up.
fn stand_up_sound(game: &mut Game, vehicle: i32) {
    let cushion = peek(game, vehicle)
        .filter(|v| !v.removed && v.kind.name == "minecraft:cushion")
        .map(|v| v.pos);
    if let Some(at) = cushion {
        let name = "minecraft:entity.cushion.get_up";
        crate::mob_gear::sound_at(game, name, magnetite_entity::NEUTRAL, at, 1.0, 1.0);
    }
}

// Takes a rider off its vehicle. The place beside the vehicle or None when a plugin keeps it there.
fn take_off(game: &mut Game, passenger: i32) -> Option<Option<Landing>> {
    let p = peek(game, passenger)?;
    let Some(vehicle) = p.vehicle else {
        return Some(None);
    };
    // A vehicle that is gone cannot keep its rider.
    if let Some(v) = peek(game, vehicle)
        && vehicle_events::exit(Ref::of(v), Ref::of(p), !v.removed)
    {
        return None;
    }
    ride_event(
        game,
        passenger,
        vehicle,
        magnetite_entity::gameevent::GameEvent::EntityDismount,
    );
    let at = landing(game, vehicle, passenger);
    if let Some(v) = game.entities.get_mut(vehicle) {
        v.passengers.retain(|&x| x != passenger);
    }
    crate::mob_gear::ghast_unboarded(game, vehicle);
    stand_up_sound(game, vehicle);
    let first = game
        .entities
        .get(vehicle)
        .and_then(|v| v.passengers.first().copied());
    let first_player = first
        .and_then(|f| peek(game, f).map(|e| e.is_player()))
        .unwrap_or(false);
    if let Some(v) = game.entities.get_mut(vehicle) {
        v.player_rider = first_player;
    }
    if let Some(p) = game.entities.get_mut(passenger) {
        p.vehicle = None;
        p.boarding_cooldown = if p.is_player() { 0 } else { 60 };
    }
    Some(at)
}

fn publish(game: &mut Game, id: i32) {
    if let (Some(s), Some(p)) = (
        peek(game, id).map(|e| e.pub_state()),
        game.entities.published(id),
    ) {
        p.publish(&s);
    }
}

// How many entities carry an entity.
fn carriers(game: &Game, id: i32) -> usize {
    let below = |&id: &i32| peek(game, id)?.vehicle;
    std::iter::successors(below(&id), below).count()
}

/// Per tick work.
pub(crate) fn tick(game: &mut Game) {
    super::spin::tick(game);
    crate::dispense_entity::tick_fuses(game);
    let before = game.dims.active;
    let mut ids: Vec<i32> = game.ridden.keys().copied().collect();
    // A stack of riders is placed from the ground up in one world after the other.
    ids.sort_by_cached_key(|&id| (game.dim_of(id), carriers(game, id), id));
    for vid in ids {
        let dim = game.dim_of(vid);
        game.enter(dim);
        let Some(v) = peek(game, vid) else {
            release_all(game, vid);
            continue;
        };
        if v.removed {
            release_all(game, vid);
            continue;
        }
        // Drop riders that left or whose vehicle field changed.
        let list: Vec<i32> = v.passengers.clone();
        let mut keep = Vec::new();
        let mut leave = Vec::new();
        for pid in list {
            match peek(game, pid) {
                Some(p) if p.vehicle == Some(vid) && !p.removed => {
                    if sneaking(p) && p.is_player() {
                        leave.push(pid);
                    } else {
                        keep.push(pid);
                    }
                }
                _ => {}
            }
        }
        if let Some(v) = game.entities.get_mut(vid) {
            v.passengers = keep.iter().chain(leave.iter()).copied().collect();
        }
        for pid in leave {
            dismount(game, pid);
        }
        steer(game, vid);
        position_riders(game, vid);
        super::rider_effects::tell(game, vid);
        send_passengers(game, vid);
    }
    game.enter(before);
}

// A mob in the front seat leads a mob it rides.
fn steer(game: &mut Game, vid: i32) {
    let Some(v) = peek(game, vid).filter(|v| v.mob().is_some()) else {
        return;
    };
    let rider = v.passengers.first().copied().filter(|&r| {
        v.can_be_led()
            && peek(game, r).is_some_and(|p| {
                p.mob().is_some() && magnetite_entity::mob::steer::leads(p.kind, v.kind)
            })
    });
    if let Some(v) = game.entities.get_mut(vid) {
        v.set_led(rider.is_some());
    }
    if let Some(r) = rider
        && let Some((rider, mount)) = game.entities.get_pair(r, vid)
    {
        rider.steer(mount);
    }
}

/// Seats everyone who rides an entity at any height again.
pub(crate) fn place_riders(game: &mut Game, id: i32) {
    let mut left = vec![id];
    while let Some(v) = left.pop() {
        let riders = peek(game, v).map_or_else(Vec::new, |v| v.passengers.clone());
        if !riders.is_empty() {
            position_riders(game, v);
            left.extend(riders);
        }
    }
}

fn position_riders(game: &mut Game, vid: i32) {
    let Some(v) = peek(game, vid) else {
        return;
    };
    let list = v.passengers.clone();
    let mut spots = Vec::new();
    for (i, &pid) in list.iter().enumerate() {
        if let Some(p) = peek(game, pid) {
            spots.push((pid, v.rider_position(p, i), v.yaw, p.is_player()));
        }
    }
    let boat = matches!(v.ext(), Some(magnetite_entity::Ext::Boat(_)));
    let full = list.len() == v.max_passengers();
    for (pid, at, vyaw, player) in spots {
        if let Some(p) = game.entities.get_mut(pid) {
            p.pos = at;
            p.vel = Vec3::ZERO;
            p.fall_distance = 0.0;
            if boat && !player {
                p.turn_in_boat(vyaw, full);
            }
        }
        game.rehome(pid);
        publish(game, pid);
    }
}

fn send_passengers(game: &mut Game, vid: i32) {
    let Some(v) = peek(game, vid) else {
        return;
    };
    let now = v.passengers.clone();
    let Some(last) = game.ridden.get_mut(&vid) else {
        return;
    };
    if last.riders != now {
        let packet = SetPassengers {
            vehicle: vid,
            passengers: now.iter().map(|&p| VarInt(p)).collect(),
        };
        // A player does not track itself but shows who sits on it.
        if let Some(own) = game.views.get(&vid) {
            own.link.send(&packet);
        }
        game.outbox
            .push(Outgoing::Tracking(vid, Arc::new(packet.to_bytes())));
        last.riders = now.clone();
    }
    if now.is_empty() {
        game.ridden.remove(&vid);
    }
}

/// Frees an entity that is about to leave the world from its mount and its riders.
pub(crate) fn part(game: &mut Game, id: i32, why: Gone) {
    let Some(e) = peek(game, id) else {
        return;
    };
    let mount = e.vehicle.filter(|_| why.destroys());
    let riders = match why {
        Gone::Unload => Vec::new(),
        _ => e.passengers.clone(),
    };
    if let Some(vehicle) = mount {
        let_go(game, vehicle, id);
    }
    for rider in riders {
        if peek(game, rider).is_some_and(|r| r.vehicle == Some(id)) {
            let at = landing(game, id, rider).filter(|_| why.destroys());
            let_go(game, id, rider);
            if let Some(at) = at {
                settle(game, rider, at);
            }
        }
    }
}

// A rider loses its mount where it is.
fn let_go(game: &mut Game, vehicle: i32, rider: i32) {
    if let (Some(v), Some(r)) = (peek(game, vehicle), peek(game, rider)) {
        vehicle_events::exit(Ref::of(v), Ref::of(r), true);
        let event = magnetite_entity::gameevent::GameEvent::EntityDismount;
        ride_event(game, rider, vehicle, event);
    }
    if let Some(v) = game.entities.get_mut(vehicle) {
        v.passengers.retain(|&x| x != rider);
    }
    if let Some(r) = game.entities.get_mut(rider) {
        r.vehicle = None;
        r.boarding_cooldown = if r.is_player() { 0 } else { 60 };
    }
}

// The vehicle is gone.
fn release_all(game: &mut Game, vid: i32) {
    game.ridden.remove(&vid);
    let ids: Vec<i32> = game
        .entities
        .ids()
        .into_iter()
        .filter(|&i| peek(game, i).is_some_and(|e| e.vehicle == Some(vid)))
        .collect();
    for id in ids {
        // A removed vehicle still names itself in the exit event of each rider.
        if let (Some(v), Some(p)) = (peek(game, vid), peek(game, id)) {
            vehicle_events::exit(Ref::of(v), Ref::of(p), false);
        }
        if let Some(e) = game.entities.get_mut(id) {
            e.vehicle = None;
            e.boarding_cooldown = 60;
        }
    }
}

fn is_furnace(e: &GameEntity) -> bool {
    matches!(e.ext(), Some(magnetite_entity::Ext::Cart(c)) if c.kind == magnetite_entity::CartKind::Furnace)
}

// One minecart pushed by another.
fn cart_push(game: &mut Game, this: i32, other: i32) {
    let (Some(a), Some(b)) = (peek(game, this), peek(game, other)) else {
        return;
    };
    let (ap, bp, av, bv, ayaw) = (a.pos, b.pos, a.vel, b.vel, a.yaw);
    let (a_furnace, b_furnace) = (is_furnace(a), is_furnace(b));
    let (mut xa, mut za) = (bp.x - ap.x, bp.z - ap.z);
    let dd = xa * xa + za * za;
    if dd < 9.999_999_747_378_752e-5 {
        return;
    }
    let dd = dd.sqrt();
    let pow = (1.0 / dd).min(1.0);
    xa = xa / dd * pow * 0.1 * 0.5;
    za = za / dd * pow * 0.1 * 0.5;
    let (xo, zo) = (bp.x - ap.x, bp.z - ap.z);
    let len = (xo * xo + zo * zo).sqrt();
    let rad = ayaw * 0.017_453_292;
    let (fx, fz) = (f64::from(rad.cos()), f64::from(rad.sin()));
    let dot = ((xo / len) * fx + (zo / len) * fz).abs();
    // Only carts lined up along the facing push each other.
    if dot < 0.800_000_011_920_929 {
        return;
    }
    let (new_a, new_b) = if b_furnace && !a_furnace {
        (
            av.multiply(0.2, 1.0, 0.2) + Vec3::new(bv.x - xa, 0.0, bv.z - za),
            bv.multiply(0.95, 1.0, 0.95),
        )
    } else if !b_furnace && a_furnace {
        (
            av.multiply(0.95, 1.0, 0.95),
            bv.multiply(0.2, 1.0, 0.2) + Vec3::new(av.x + xa, 0.0, av.z + za),
        )
    } else {
        let (xdd, zdd) = ((bv.x + av.x) / 2.0, (bv.z + av.z) / 2.0);
        (
            av.multiply(0.2, 1.0, 0.2) + Vec3::new(xdd - xa, 0.0, zdd - za),
            bv.multiply(0.2, 1.0, 0.2) + Vec3::new(xdd + xa, 0.0, zdd + za),
        )
    };
    if let Some(e) = game.entities.get_mut(this) {
        e.vel = new_a;
        e.sync_velocity = true;
    }
    if let Some(e) = game.entities.get_mut(other) {
        e.vel = new_b;
        e.sync_velocity = true;
    }
}
