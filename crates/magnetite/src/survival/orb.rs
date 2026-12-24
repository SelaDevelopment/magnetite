// Experience orbs in a tile.

use super::{is_dead, state, xp};
use crate::entities::LeaseView;
use crate::game::GameEntity;
use magnetite_command::GameMode;
use magnetite_data::entities as entity_types;
use magnetite_entity::Gone;
use magnetite_entity::{Aabb, Effect, Vec3, pickup_area, player_type};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::TakeItemEntity;
use magnetite_world::ChunkPos;
use std::sync::Arc;

fn orb_kind() -> u32 {
    static K: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *K.get_or_init(|| entity_types::by_name("minecraft:experience_orb").map_or(u32::MAX, |t| t.id))
}

/// One orb tick, movement, merging and pickup.
pub(crate) fn tick(
    view: &LeaseView<'_, '_>,
    id: i32,
    e: &mut GameEntity,
    tick: u64,
    fx: &mut Vec<Effect>,
) {
    e.tick_orb(view, fx);
    if e.removed {
        return;
    }
    let age = e.orb().map_or(0, |o| o.age);
    if age % 20 == 1 {
        merge(view, id, e, fx);
    }
    if !e.removed {
        pickup(view, id, e, tick, fx);
    }
}

fn merge(view: &LeaseView<'_, '_>, id: i32, e: &mut GameEntity, fx: &mut Vec<Effect>) {
    let area = e.bbox().inflate(0.5, 0.5, 0.5);
    let mut ids = Vec::new();
    view.ids_near(&area, &mut ids);
    let value = e.orb().map_or(0, |o| o.value);
    for other in ids {
        if other == id || (other - id) % 40 != 0 {
            continue;
        }
        let Some(s) = view.entities.published(other).map(|p| p.read()) else {
            continue;
        };
        if s.kind != orb_kind()
            || !s.alive
            || !view.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z))
        {
            continue;
        }
        // Safe because the other orb is in this lease and differs from the orb being ticked.
        let Some(o) = (unsafe { view.entities.get_unchecked(other) }) else {
            continue;
        };
        let other_box = o.bbox();
        let (ov, oc, oa) = match o.orb() {
            Some(d) => (d.value, d.count, d.age),
            None => continue,
        };
        if o.removed || ov != value || !other_box.intersects(&area) {
            continue;
        }
        if magnetite_entity::mob_hooks::orb_merge(e, o) {
            continue;
        }
        if let Some(me) = e.orb_mut() {
            me.count += oc;
            me.age = me.age.min(oa);
        }
        o.remove(Gone::Merge, fx);
        if let Some(p) = view.entities.published(other) {
            p.publish(&o.pub_state());
        }
    }
}

fn pickup(view: &LeaseView<'_, '_>, id: i32, e: &mut GameEntity, tick: u64, fx: &mut Vec<Effect>) {
    let item_box = e.bbox();
    let mut ids = Vec::new();
    view.ids_near(&item_box.inflate(1.0, 0.5, 1.0), &mut ids);
    let player = player_type();
    for pid in ids {
        let Some(s) = view.entities.published(pid).map(|p| p.read()) else {
            continue;
        };
        if s.kind != player.id
            || !s.alive
            || !view.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z))
        {
            continue;
        }
        let pbox = Aabb::of_entity(Vec3::new(s.x, s.y, s.z), player.width, player.height);
        if !pickup_area(pbox).intersects(&item_box) {
            continue;
        }
        // Safe because the player is in this lease and is not the orb being ticked.
        let Some(p) = (unsafe { view.entities.get_unchecked(pid) }) else {
            continue;
        };
        if is_dead(p)
            || p.player()
                .is_some_and(|s| s.game_mode == GameMode::Spectator)
        {
            continue;
        }
        if !e.own_touch(pid) || state(p).is_none_or(|s| s.xp_delay > 0) {
            continue;
        }
        // Paper asks the pickup event first.
        if crate::player_events::pickup_exp(
            pid,
            id,
            e.pos.to_array(),
            e.orb().map_or(0, |o| o.value),
        ) {
            continue;
        }
        let cooldown =
            crate::player_events::exp_cooldown(pid, 2, crate::player_events::COOLDOWN_ORB);
        if let Some(st) = state(p) {
            st.xp_delay = cooldown;
        }
        fx.push(Effect::Tracking {
            id,
            packet: Arc::new(
                TakeItemEntity {
                    item_id: id,
                    collector_id: pid,
                    amount: 1,
                }
                .to_bytes(),
            ),
        });
        if let Some(sim) = p.player() {
            sim.link.send(&TakeItemEntity {
                item_id: id,
                collector_id: pid,
                amount: 1,
            });
        }
        let value = e.orb().map_or(0, |o| o.value);
        let left = xp::repair_with_xp(p, value, (id, e.pos.to_array()));
        if left > 0 {
            let amount = crate::player_events::exp_change(pid, id, left);
            xp::give_experience_points(p, amount, tick, fx);
        }
        let done = match e.orb_mut() {
            Some(o) => {
                o.count -= 1;
                o.count <= 0
            }
            None => true,
        };
        if done {
            e.remove(Gone::Pickup, fx);
            return;
        }
    }
}
