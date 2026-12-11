// Melee combat like vanilla Player attack and Mob doHurtTarget, with enchantment effects.

mod allies;
mod attack;
mod effects;
mod mob_melee;
mod spear;
mod weapon;
mod worn;

#[cfg(test)]
mod hazard_tests;
#[cfg(test)]
mod spear_tests;
#[cfg(test)]
mod tests;

pub(crate) use allies::{can_harm_ids, player_hit_allowed};
pub(crate) use attack::{Arena, SpinHit, player_attack, smash_landing};
pub(crate) use effects::apply as apply_fired;
pub(crate) use magnetite_entity::item_info::swing_packet;
pub(crate) use mob_melee::melee as mob_melee;
pub(crate) use weapon::{creative, disable_blocking, mob_disables_blocking, pierces, wear_slot};
pub(crate) use worn::{armor_fraction, immune, mob_tick, player_tick, protection, sync_worn};

use crate::game::GameEntity;
use magnetite_command::GameMode;
use magnetite_entity::enchant_fx::ActiveEffect;
use magnetite_entity::loot::{LootAttack, LootEntity, MoveFlags};
use magnetite_entity::{DamageSource, Vec3};
use magnetite_protocol::types::ItemStack;
use std::sync::atomic::Ordering;

/// Combat state of a player, like the attack strength ticker and the active location effects.
#[derive(Debug, Default)]
pub(crate) struct Melee {
    /// Ticks since the last swing, like attackStrengthTicker.
    pub ticker: i32,
    /// Main hand stack of the last tick, another item resets the ticker.
    pub last_main: ItemStack,
    /// Ground state when the last tick ended, before the newest movement arrived.
    pub ground_before: bool,
    /// Position when the last tick ended.
    pub last_pos: Option<Vec3>,
    /// Movement of the last tick, like getKnownMovement.
    pub known_movement: Vec3,
    /// Worn and held stacks the modifiers were made from, feet to head then both hands.
    pub worn: [ItemStack; 6],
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
    /// Ticks the player has lived, for periodic tick conditions.
    pub age: i32,
    /// Enchantment attribute modifiers added from worn items, by attribute and id.
    pub enchant_mods: Vec<(String, String)>,
    /// A mace smash on a grounded victim asks for block particles at the next landing.
    pub smash_particles: bool,
    /// Entities a charging spear hit with the tick and whether they live, like vanilla.
    pub stabbed: Vec<(i32, u64, bool)>,
}

/// Runs work on the entities of a player's lease, like an attack from a packet.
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
    };
    f(&arena)
}

/// The stab action of a spear, like handlePlayerAction with STAB.
pub(crate) fn stab_action(ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>) {
    let (player, effects) = (&mut *ctx.player, &mut ctx.out.effects);
    in_lease(ctx.lease, ctx.shared, |a| spear::stab(a, player, effects));
}

/// A kinetic weapon starts its charge, with its use sound for others, like Item use.
pub(crate) fn start_charge(ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>, item: &ItemStack) {
    spear::start_charge(ctx.player, item, &mut ctx.out.effects);
}

/// One tick of a charging kinetic weapon, like ItemStack onUseTick.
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

/// Attack strength between zero and one, like getAttackStrengthScale.
pub(crate) fn strength(e: &mut GameEntity, partial: f32) -> f32 {
    let delay = strength_delay(e);
    let ticker = crate::survival::state(e).map_or(0, |s| s.melee.ticker);
    ((ticker as f32 + partial) / delay).clamp(0.0, 1.0)
}

/// Ticks a full swing takes with the attack speed, like getCurrentItemAttackStrengthDelay.
pub(crate) fn strength_delay(e: &mut GameEntity) -> f32 {
    crate::survival::equip::sync(e);
    let speed = crate::survival::state(e).map_or(4.0, |s| s.attrs.value("attack_speed"));
    (1.0 / speed * 20.0) as f32
}

/// True when the held item needs more charge before it may attack, like cannotAttackWithItem.
pub(crate) fn too_weak(e: &mut GameEntity, item: &ItemStack, tolerance: i32) -> bool {
    let required = weapon::minimum_charge(item);
    let ticker = crate::survival::state(e).map_or(0, |s| s.melee.ticker);
    let optimistic = (ticker + tolerance) as f32 / strength_delay(e);
    required > 0.0 && optimistic < required
}

/// Resets the attack strength ticker, like resetAttackStrengthTicker after a swing.
pub(crate) fn reset_strength(e: &mut GameEntity) {
    if let Some(st) = crate::survival::state(e) {
        st.melee.ticker = 0;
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

fn mode_name(m: GameMode) -> &'static str {
    match m {
        GameMode::Survival => "survival",
        GameMode::Creative => "creative",
        GameMode::Adventure => "adventure",
        GameMode::Spectator => "spectator",
    }
}

/// An entity as enchantment conditions see it, a player with its gear, food and game mode.
pub(crate) fn loot_of(e: &GameEntity) -> LootEntity {
    let mut out = e.loot_entity();
    if let Some(p) = e.player() {
        let inv = &p.inventory;
        out.equipment = [
            ("mainhand", inv.selected),
            ("offhand", 40),
            ("feet", 36),
            ("legs", 37),
            ("chest", 38),
            ("head", 39),
        ]
        .into_iter()
        .filter_map(|(name, i)| Some((name, inv.slots.get(i)?.clone())))
        .collect();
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

/// The damage behind a melee hit as conditions see it, the attacker hits directly.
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
