// Melee combat.

mod aim;
mod allies;
mod attack;
mod effects;
mod guard;
mod item_hit;
mod mob_melee;
mod shots;
mod spear;
mod strike;
mod weapon;
mod worn;

#[cfg(test)]
mod aim_tests;
#[cfg(test)]
mod hazard_tests;
#[cfg(test)]
mod hook_tests;
#[cfg(test)]
mod kill_tests;
#[cfg(test)]
mod motion_tests;
#[cfg(test)]
mod spear_tests;
#[cfg(test)]
mod tests;

pub(crate) use aim::{Aim, clip_with_fluids};
pub(crate) use allies::{
    allied, can_harm_ids, is_tame, player_hit_allowed, teamed, teams_allow, teams_push,
};
pub(crate) use attack::{
    Arena, SpinHit, gear_of, hurt_victim, is_living, player_attack, push_back, responds,
    smash_landing,
};
pub(crate) use attack::{attribute, strikes};
pub(crate) use effects::{apply as apply_fired, ignite, singe};
pub(crate) use guard::{Guard, disable_blocking};
pub(crate) use item_hit::{answer, answered_hit, body_hit, item_hit, missile_hit};
pub(crate) use magnetite_entity::item_info::swing_packet;
pub(crate) use mob_melee::{hurt_player, melee as mob_melee};
pub(crate) use shots::{shot, struck_block};
pub(crate) use spear::mob_charge;
pub(crate) use strike::{strike, tint_arrow};
pub(crate) use weapon::{bound, break_event, creative, mob_disables_blocking, pierces, wear_slot};
pub(crate) use worn::{armor_scale, immune, mob_tick, player_tick, protection, sync_worn};

use crate::game::GameEntity;
use magnetite_command::GameMode;
use magnetite_entity::enchant_fx::ActiveEffect;
use magnetite_entity::loot::{LootAttack, LootEntity, MoveFlags};
use magnetite_entity::{DamageSource, Vec3, mth};
use magnetite_protocol::types::ItemStack;
use std::sync::atomic::Ordering;

/// Remembers whom an entity hit last.
pub(crate) fn note_victim(e: &mut GameEntity, victim: Option<i32>, tick: u64) {
    let victim = victim.map(|id| (id, tick));
    if let Some(p) = e.player_mut() {
        p.survival.last_victim = victim;
    } else if let Some(m) = e.mob_mut() {
        m.last_victim = victim;
    }
}

/// Combat state of a player.
#[derive(Debug, Default)]
pub(crate) struct Melee {
    /// Ticks since the last swing.
    pub ticker: i32,
    /// Main hand stack of the last tick.
    pub last_main: ItemStack,
    /// Ground state when the last tick ended.
    pub ground_before: bool,
    /// Position when the last tick ended.
    pub last_pos: Option<Vec3>,
    /// Movement of the last tick.
    pub known_movement: Vec3,
    /// Worn and held stacks the modifiers were made from.
    pub worn: [ItemStack; 8],
    /// Location effects that are active.
    pub active: Vec<ActiveEffect>,
    /// Slots whose item changed and still need their location effects run.
    pub pending: Vec<&'static str>,
    /// Block position of the last location check.
    pub block: Option<[i32; 3]>,
    /// Some worn enchantment has location changed effects.
    pub has_location: bool,
    /// Some worn enchantment has tick effects.
    pub has_tick: bool,
    /// Some worn enchantment grants damage immunity.
    pub has_immunity: bool,
    /// Ticks the player has lived.
    pub age: i32,
    /// Enchantment attribute modifiers added from worn items.
    pub enchant_mods: Vec<(String, String)>,
    /// A mace smash on a grounded victim asks for block particles at the next landing.
    pub smash_particles: bool,
    /// Entities a charging spear hit with the tick and whether they live.
    pub stabbed: Vec<(i32, u64, bool)>,
}

/// Runs work on the entities of a player's lease.
pub(crate) fn in_lease<R>(
    lease: &magnetite_lattice::TileLease<'_>,
    shared: &crate::game::Shared<'_>,
    f: impl FnOnce(&Arena<'_>) -> R,
) -> R {
    let view = crate::entities::LeaseView::new(lease, shared);
    let near = |area: &magnetite_entity::Aabb| {
        let mut ids = Vec::new();
        view.ids_near(area, &mut ids);
        ids
    };
    let ours = |id: i32| {
        shared.entities.published(id).is_some_and(|pb| {
            let s = pb.read();
            lease.covers(magnetite_world::ChunkPos::new(s.chunk_x, s.chunk_z))
        })
    };
    let arena = Arena {
        entities: shared.entities,
        tick: shared.tick,
        blocks: &view,
        near: &near,
        ours: &ours,
        teams: Some(shared.scoreboard),
        dragons: shared.dragons,
        shielded: &|who, at| crate::interact::shielded(shared, who, at),
    };
    f(&arena)
}

/// Block and entity reach of a player.
pub(crate) fn click_reach(e: &GameEntity) -> (f64, f64) {
    let Some(p) = e.player() else {
        return (0.0, 0.0);
    };
    let far = p.game_mode == GameMode::Creative;
    (
        p.survival.attrs.value("block_interaction_range") + if far { 0.5 } else { 0.0 },
        p.survival.attrs.value("entity_interaction_range") + if far { 2.0 } else { 0.0 },
    )
}

/// What a player looks at.
pub(crate) fn aim(ctx: &crate::packets::PlayerCtx<'_, '_, '_>, blocks: f64, entities: f64) -> Aim {
    in_lease(ctx.lease, ctx.shared, |a| {
        aim::aim(a, ctx.player, blocks, entities)
    })
}

/// The block a player looks at with the face and the exact point.
pub(crate) fn aimed_block(
    ctx: &crate::packets::PlayerCtx<'_, '_, '_>,
    reach: f64,
) -> Option<([i32; 3], magnetite_block::Dir, Vec3)> {
    let e = &*ctx.player;
    let eye = e.pos + Vec3::new(0.0, e.eye_height(), 0.0);
    let to = eye + mth::view_vector(e.yaw, e.pitch) * reach;
    in_lease(ctx.lease, ctx.shared, |a| {
        aim::clip_blocks(a.blocks, eye, to)
    })
}

/// True when an entity stands between the eye of a player and a point.
pub(crate) fn entity_before(ctx: &crate::packets::PlayerCtx<'_, '_, '_>, to: Vec3) -> bool {
    in_lease(ctx.lease, ctx.shared, |a| {
        aim::entity_before(a, ctx.player, to)
    })
}

/// The stab action of a spear.
pub(crate) fn stab_action(ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>) {
    let (player, effects) = (&mut *ctx.player, &mut ctx.out.effects);
    in_lease(ctx.lease, ctx.shared, |a| spear::stab(a, player, effects));
}

/// A kinetic weapon starts its charge.
pub(crate) fn start_charge(ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>, item: &ItemStack) {
    spear::start_charge(ctx.player, item, &mut ctx.out.effects);
}

/// One tick of a charging kinetic weapon.
pub(crate) fn charge(
    ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>,
    held: &ItemStack,
    hand: u8,
    used: i32,
) {
    let (player, effects) = (&mut *ctx.player, &mut ctx.out.effects);
    in_lease(ctx.lease, ctx.shared, |a| {
        spear::charge_tick(a, player, held, hand, used, effects);
    });
}

/// Attack strength between zero and one.
pub(crate) fn strength(e: &mut GameEntity, partial: f32) -> f32 {
    let delay = strength_delay(e);
    let ticker = crate::survival::state(e).map_or(0, |s| s.melee.ticker);
    ((ticker as f32 + partial) / delay).clamp(0.0, 1.0)
}

/// Ticks a full swing takes with the attack speed.
pub(crate) fn strength_delay(e: &mut GameEntity) -> f32 {
    crate::survival::equip::sync(e);
    let speed = crate::survival::state(e).map_or(4.0, |s| s.attrs.value("attack_speed"));
    (1.0 / speed * 20.0) as f32
}

/// True when the held item needs more charge before it may attack.
pub(crate) fn too_weak(e: &mut GameEntity, item: &ItemStack, tolerance: i32) -> bool {
    let required = weapon::minimum_charge(item);
    let ticker = crate::survival::state(e).map_or(0, |s| s.melee.ticker);
    let optimistic = (ticker + tolerance) as f32 / strength_delay(e);
    required > 0.0 && optimistic < required
}

/// Resets the attack strength ticker.
pub(crate) fn reset_strength(e: &mut GameEntity) {
    if let Some(st) = crate::survival::state(e) {
        st.melee.ticker = 0;
    }
}

/// Resets the attack strength ticker after an attack unless a plugin keeps it.
pub(crate) fn spend_strength(e: &mut GameEntity, victim: &GameEntity) {
    let strength = strength(e, 0.0);
    if !crate::deeds::cooldown_reset(e.id, victim, strength) {
        reset_strength(e);
    }
}

/// Main hand stack of a player or a mob.
pub(crate) fn main_hand(e: &GameEntity) -> ItemStack {
    match e.player() {
        Some(p) => p.inventory.slots[p.inventory.selected].clone(),
        None => e.equipment(0),
    }
}

fn flag_on(e: &GameEntity, flag: i64) -> bool {
    e.player()
        .is_some_and(|p| p.host.flags.load(Ordering::Relaxed) & flag != 0)
}

/// True for a player flying with creative flight.
pub(crate) fn flying(e: &GameEntity) -> bool {
    flag_on(e, crate::host::flag::FLYING)
}

pub(crate) fn mode_name(m: GameMode) -> &'static str {
    match m {
        GameMode::Survival => "survival",
        GameMode::Creative => "creative",
        GameMode::Adventure => "adventure",
        GameMode::Spectator => "spectator",
    }
}

/// An entity as enchantment conditions see it.
pub(crate) fn loot_of(e: &GameEntity) -> LootEntity {
    let mut out = e.loot_entity();
    if let Some(p) = e.player() {
        out.equipment = crate::player_equip::gear(p);
        out.moving = MoveFlags {
            sneaking: flag_on(e, crate::host::flag::SNEAKING),
            flying: flying(e),
            ..out.moving
        };
        out.player = Some((mode_name(p.game_mode), p.survival.food));
        out.age = p.survival.melee.age;
        out.movement = p.survival.melee.known_movement.to_array();
    }
    if e.vehicle.is_some() && out.vehicle.is_none() {
        out.vehicle = Some(Box::default());
    }
    out
}

/// The damage behind a melee hit as conditions see it.
pub(crate) fn melee_attack(src: &DamageSource, attacker: &LootEntity) -> LootAttack {
    let player = (attacker.kind == "minecraft:player").then(|| attacker.clone());
    LootAttack {
        damage: src.type_name().to_owned(),
        source: Some(attacker.clone()),
        direct: Some(attacker.clone()),
        attacker: Some(attacker.clone()),
        direct_attacker: Some(attacker.clone()),
        player,
    }
}
