// Mob effects, their tick behaviour, attribute modifiers and packets.

use super::{damage, food, state};
use crate::game::GameEntity;
use magnetite_data::registries::MOB_EFFECT;
use magnetite_entity::entity_events::{
    EffectCause, EffectFacts, Who, action, cause, listening_effect, potion_effect,
};
use magnetite_entity::{ADD_MULTIPLIED_TOTAL, ADD_VALUE, DamageSource, Effect, Modifier};
use magnetite_protocol::packets::play::{RemoveMobEffect, UpdateMobEffect};

/// One running effect on a player.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ActiveEffect {
    /// Mob effect registry id.
    pub id: i32,
    /// Level minus one.
    pub amplifier: i32,
    /// Ticks left, minus one for infinite.
    pub duration: i32,
    /// From a beacon or conduit.
    pub ambient: bool,
    /// Shows particles.
    pub visible: bool,
    /// Shows the icon.
    pub icon: bool,
}

impl ActiveEffect {
    /// New visible effect by name, none for unknown names.
    pub fn named(name: &str, amplifier: i32, duration: i32) -> Option<Self> {
        Some(Self {
            id: MOB_EFFECT.id(name)? as i32,
            amplifier: amplifier.clamp(0, 255),
            duration,
            ambient: false,
            visible: true,
            icon: true,
        })
    }

    /// Registry name without namespace.
    pub fn name(&self) -> &'static str {
        let n = MOB_EFFECT.name(self.id as u32).unwrap_or("minecraft:speed");
        n.strip_prefix("minecraft:").unwrap_or(n)
    }

    /// Update packet for the owner.
    pub fn packet(&self, entity: i32) -> UpdateMobEffect {
        UpdateMobEffect {
            entity_id: entity,
            effect: self.id,
            amplifier: self.amplifier,
            duration: self.duration,
            flags: u8::from(self.ambient) | u8::from(self.visible) << 1 | u8::from(self.icon) << 2,
        }
    }
}

/// Attribute modifiers of an effect per level.
fn modifiers(name: &str) -> &'static [(&'static str, f64, u8)] {
    match name {
        "speed" => &[("movement_speed", 0.2f32 as f64, ADD_MULTIPLIED_TOTAL)],
        "slowness" => &[("movement_speed", -0.15f32 as f64, ADD_MULTIPLIED_TOTAL)],
        "haste" => &[("attack_speed", 0.1f32 as f64, ADD_MULTIPLIED_TOTAL)],
        "mining_fatigue" => &[("attack_speed", -0.1f32 as f64, ADD_MULTIPLIED_TOTAL)],
        "strength" => &[("attack_damage", 3.0, ADD_VALUE)],
        "weakness" => &[("attack_damage", -4.0, ADD_VALUE)],
        "jump_boost" => &[("safe_fall_distance", 1.0, ADD_VALUE)],
        "health_boost" => &[("max_health", 4.0, ADD_VALUE)],
        "absorption" => &[("max_absorption", 4.0, ADD_VALUE)],
        "invisibility" => &[("waypoint_transmit_range", -1.0, ADD_MULTIPLIED_TOTAL)],
        "luck" => &[("luck", 1.0, ADD_VALUE)],
        "unluck" => &[("luck", -1.0, ADD_VALUE)],
        _ => &[],
    }
}

// Particle list and ambience flag shown around a player, like vanilla updateInvisibilityStatus.
fn sync_particles(e: &mut GameEntity) {
    use magnetite_data::entity_data::living_entity as le;
    use magnetite_protocol::types::MetaValue;
    let Some(st) = state(e) else {
        return;
    };
    if st.effects.is_empty() {
        super::set_meta(
            e,
            le::DATA_EFFECT_PARTICLES.index,
            MetaValue::Particles(Vec::new()),
        );
        return;
    }
    let (list, ambient) =
        magnetite_entity::effect_particles(st.effects.iter().map(|f| (f.id, f.ambient, f.visible)));
    super::set_meta(
        e,
        le::DATA_EFFECT_PARTICLES.index,
        MetaValue::Particles(list),
    );
    super::set_meta(
        e,
        le::DATA_EFFECT_AMBIENCE_ID.index,
        MetaValue::Boolean(ambient),
    );
}

// The omens play a sound when they first appear, like vanilla MobEffect onEffectAdded.
fn added_sound(e: &GameEntity, name: &str, fx: &mut Vec<Effect>) {
    let Some(sound) = magnetite_entity::added_sound(name) else {
        return;
    };
    let seed = e.id as i64 ^ e.age as i64;
    if let Some(packet) =
        magnetite_entity::sound_packet(&sound, magnetite_entity::PLAYERS, e.pos, 1.0, 1.0, seed)
    {
        fx.push(Effect::Sound { pos: e.pos, packet });
    }
}

/// True for effects that act once and never last.
fn instant(name: &str) -> bool {
    matches!(name, "instant_health" | "instant_damage")
}

pub(super) fn apply_modifiers(e: &mut GameEntity, fx: &ActiveEffect) {
    let name = fx.name();
    let Some(st) = state(e) else {
        return;
    };
    for &(attr, amount, op) in modifiers(name) {
        st.attrs.add_modifier(
            attr,
            Modifier {
                id: format!("minecraft:effect.{name}"),
                amount: amount * (fx.amplifier + 1) as f64,
                op,
            },
        );
    }
}

fn remove_modifiers(e: &mut GameEntity, name: &str) {
    let Some(st) = state(e) else {
        return;
    };
    for &(attr, _, _) in modifiers(name) {
        st.attrs
            .remove_modifier(attr, &format!("minecraft:effect.{name}"));
    }
}

/// True if the player has an effect.
pub(crate) fn has_effect(e: &GameEntity, name: &str) -> bool {
    effect_of(e, name).is_some()
}

/// The running effect by name.
pub(crate) fn effect_of<'a>(e: &'a GameEntity, name: &str) -> Option<&'a ActiveEffect> {
    let id = MOB_EFFECT.id(name)? as i32;
    e.player()?.survival.effects.iter().find(|f| f.id == id)
}

/// Level of an effect, zero when absent.
pub(crate) fn level_of(e: &GameEntity, name: &str) -> i32 {
    effect_of(e, name).map_or(0, |f| f.amplifier + 1)
}

/// Mining speed factor from haste and mining fatigue, for the dig code.
pub(crate) fn dig_speed_factor(e: &GameEntity) -> f32 {
    let mut speed = 1.0;
    let haste = level_of(e, "haste").max(level_of(e, "conduit_power"));
    if haste > 0 {
        speed *= 1.0 + haste as f32 * 0.2;
    }
    let fatigue = level_of(e, "mining_fatigue");
    if fatigue > 0 {
        speed *= match fatigue - 1 {
            0 => 0.3,
            1 => 0.09,
            2 => 0.0027,
            _ => 8.1e-4,
        };
    }
    speed
}

/// Sets the invisible and glowing flags from the effects and the plugin set flags.
pub(crate) fn sync_flags(e: &mut GameEntity) {
    // Like Paper persistentInvisibility and the vanilla glowing tag, plugin flags hold alone.
    let (always_invisible, always_glowing) = crate::plugin_player::persistent_flags(e);
    let (invisible, glowing) = {
        let Some(st) = state(e) else {
            return;
        };
        let n = |name: &str| {
            MOB_EFFECT
                .id(name)
                .is_some_and(|i| st.effects.iter().any(|f| f.id == i as i32))
        };
        (n("invisibility"), n("glowing"))
    };
    super::set_flag_bit(e, 5, invisible || always_invisible);
    super::set_flag_bit(e, 6, glowing || always_glowing);
    sync_particles(e);
}

// The facts of a player effect for the potion event.
fn facts(f: &ActiveEffect) -> EffectFacts {
    EffectFacts {
        effect: f.id,
        duration: f.duration,
        amplifier: f.amplifier,
        ambient: f.ambient,
        particles: f.visible,
        icon: f.icon,
    }
}

// Combines a new effect into a running one of the same type, like MobEffectInstance update.
fn merge(old: &mut ActiveEffect, new: &ActiveEffect) {
    if new.amplifier > old.amplifier {
        old.amplifier = new.amplifier;
        old.duration = new.duration;
    } else if new.amplifier == old.amplifier && new.duration > old.duration {
        old.duration = new.duration;
    }
    old.visible = new.visible;
    old.ambient = new.ambient;
    old.icon = new.icon;
}

// The potion event before an effect is added, like Paper addEffect. False when cancelled.
fn may_add(e: &GameEntity, new: &ActiveEffect, why: EffectCause) -> bool {
    if !listening_effect() {
        return true;
    }
    let old = e
        .player()
        .and_then(|p| p.survival.effects.iter().find(|f| f.id == new.id))
        .cloned();
    let overrides = old.as_ref().is_some_and(|o| {
        let mut c = o.clone();
        merge(&mut c, new);
        c != *o
    });
    let how = if old.is_some() {
        action::CHANGED
    } else {
        action::ADDED
    };
    let before = old.as_ref().map(facts);
    let next = facts(new);
    match potion_effect(
        Who::of(e),
        how,
        why,
        before.as_ref(),
        Some(&next),
        overrides,
    ) {
        None => false,
        Some(o) => old.is_none() || o,
    }
}

// The potion event before a running effect goes. True when it may go.
fn may_remove(e: &GameEntity, id: i32, how: &str, why: EffectCause) -> bool {
    if !listening_effect() {
        return true;
    }
    let Some(f) = e
        .player()
        .and_then(|p| p.survival.effects.iter().find(|f| f.id == id))
        .map(facts)
    else {
        return true;
    };
    potion_effect(Who::of(e), how, why, Some(&f), None, false).is_some()
}

/// Adds or combines an effect like vanilla addEffect. Returns false when nothing changed.
pub(crate) fn add_effect(
    e: &mut GameEntity,
    new: ActiveEffect,
    why: EffectCause,
    tick: u64,
    fx: &mut Vec<Effect>,
) -> bool {
    let name = new.name();
    if instant(name) {
        let amp = new.amplifier;
        if name == "instant_health" {
            let amount = (4i64 << amp.min(30)) as f32;
            damage::heal_or_harm(e, amount, true, tick, fx);
        } else {
            let amount = (6i64 << amp.min(30)) as f32;
            damage::heal_or_harm(e, amount, false, tick, fx);
        }
        return true;
    }
    // Players shrug off effects by the immunity tags too, like the final canBeAffected.
    if state(e).is_none() || !e.can_be_affected(new.id) || !may_add(e, &new, why) {
        return false;
    }
    let id = e.id;
    let Some(st) = state(e) else {
        return false;
    };
    let mut changed = true;
    let mut added = false;
    let applied = match st.effects.iter_mut().find(|f| f.id == new.id) {
        Some(old) => {
            let before = old.clone();
            merge(old, &new);
            changed = *old != before;
            old.clone()
        }
        None => {
            st.effects.push(new.clone());
            added = true;
            new
        }
    };
    if !changed {
        return false;
    }
    if let Some(p) = e.player() {
        p.link.send(&applied.packet(id));
    }
    if added {
        added_sound(e, applied.name(), fx);
    }
    apply_modifiers(e, &applied);
    on_start(e, &applied);
    sync_flags(e);
    crate::advancements::effect_changed(e, applied.name(), true, tick);
    true
}

// Effects with a start action, absorption fills the shield at once.
fn on_start(e: &mut GameEntity, fx: &ActiveEffect) {
    if fx.name() == "absorption" {
        let amount = 4.0 * (fx.amplifier + 1) as f32;
        if let Some(st) = state(e) {
            st.absorption = st.absorption.max(amount).min(st.max_absorption());
        }
    }
}

/// Removes one effect by name after the potion event. Returns true when it went.
pub(crate) fn remove_effect(e: &mut GameEntity, name: &str, why: EffectCause) -> bool {
    let Some(id) = MOB_EFFECT.id(name).map(|i| i as i32) else {
        return false;
    };
    remove_by_id(e, id, why)
}

/// Removes one effect by registry id after the potion event. Returns true when it went.
pub(crate) fn remove_by_id(e: &mut GameEntity, id: i32, why: EffectCause) -> bool {
    may_remove(e, id, action::REMOVED, why) && take_effect(e, id)
}

// Removes one effect without asking plugins.
fn take_effect(e: &mut GameEntity, id: i32) -> bool {
    let eid = e.id;
    let Some(st) = state(e) else {
        return false;
    };
    let Some(pos) = st.effects.iter().position(|f| f.id == id) else {
        return false;
    };
    let fx = st.effects.remove(pos);
    if let Some(p) = e.player() {
        p.link.send(&RemoveMobEffect {
            entity_id: eid,
            effect: id,
        });
    }
    remove_modifiers(e, fx.name());
    if let Some(st) = state(e) {
        let (max, maxa) = (st.max_health(), st.max_absorption());
        st.health = st.health.min(max);
        st.absorption = st.absorption.min(maxa);
    }
    sync_flags(e);
    crate::advancements::effect_changed(e, fx.name(), false, 0);
    true
}

/// Removes every effect listeners let go, like removeAllEffects, returning how many went.
pub(crate) fn clear_effects(e: &mut GameEntity, why: EffectCause) -> usize {
    let ids: Vec<i32> =
        state(e).map_or_else(Vec::new, |s| s.effects.iter().map(|f| f.id).collect());
    let mut gone = 0;
    for id in ids {
        if may_remove(e, id, action::CLEARED, why) && take_effect(e, id) {
            gone += 1;
        }
    }
    gone
}

// Whether the effect acts on this tick, like vanilla shouldApplyEffectTickThisTick.
fn interval_hit(duration: i32, base: i32, amp: i32) -> bool {
    let interval = base >> amp.min(30);
    if interval > 0 {
        duration % interval == 0
    } else {
        true
    }
}

/// Runs every effect for one tick and expires finished ones.
pub(crate) fn tick(e: &mut GameEntity, tick: u64, fx: &mut Vec<Effect>) {
    let list: Vec<ActiveEffect> = match state(e) {
        Some(st) if !st.effects.is_empty() => st.effects.clone(),
        _ => return,
    };
    let mut expired = Vec::new();
    for f in &list {
        let amp = f.amplifier;
        match f.name() {
            "regeneration" if interval_hit(f.duration, 50, amp) => {
                damage::heal(
                    e,
                    1.0,
                    magnetite_entity::entity_events::regain::MAGIC_REGEN,
                    false,
                );
            }
            "poison"
                if interval_hit(f.duration, 25, amp)
                    && state(e).is_some_and(|s| s.health > 1.0) =>
            {
                let src = DamageSource::named("magic");
                damage::hurt_simple(e, &src, 1.0, tick, fx);
            }
            "wither" if interval_hit(f.duration, 40, amp) => {
                let src = DamageSource::named("wither");
                damage::hurt_simple(e, &src, 1.0, tick, fx);
            }
            "hunger" => food::add_exhaustion(e, 0.005 * (amp + 1) as f32),
            "saturation" => food::eat(e, amp + 1, 1.0),
            _ => {}
        }
        if is_dead_now(e) {
            return;
        }
        // Infinite effects count no ticks. One a listener kept past its end asks again.
        if f.duration == 0 {
            expired.push(f.id);
        } else if f.duration > 0
            && let Some(st) = state(e)
            && let Some(cur) = st.effects.iter_mut().find(|c| c.id == f.id)
        {
            cur.duration -= 1;
            if cur.duration <= 0 {
                expired.push(cur.id);
            }
        }
    }
    for id in expired {
        remove_by_id(e, id, EffectCause::of(cause::EXPIRATION));
    }
}

fn is_dead_now(e: &GameEntity) -> bool {
    super::is_dead(e)
}

/// Game mode, eyes and omens of a player for trial spawners, none for other entities.
pub(crate) fn player_facts(e: &GameEntity) -> Option<magnetite_block::PlayerFacts> {
    let p = e.player()?;
    let sneaking =
        p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & crate::host::flag::SNEAKING != 0;
    let eye = if sneaking { 1.27 } else { e.eye_height() };
    Some(magnetite_block::PlayerFacts {
        uuid: e.uuid.as_u128(),
        creative: p.creative,
        spectator: super::is_spectator(e),
        eye: [e.pos.x, e.pos.y + eye, e.pos.z],
        trial_omen: has_effect(e, "trial_omen"),
        bad_omen: effect_of(e, "bad_omen").map(|f| f.amplifier),
    })
}

/// Turns bad omen into trial omen lasting fifteen minutes per level, like vanilla trial spawners.
pub(crate) fn trial_omen(game: &mut crate::game::Game, id: i32) {
    let tick = game.tick;
    let Some(e) = game.entities.get_mut(id) else {
        return;
    };
    let Some(amp) = effect_of(e, "bad_omen").map(|f| f.amplifier) else {
        return;
    };
    let mut fx = Vec::new();
    let why = EffectCause::of(cause::UNKNOWN);
    remove_effect(e, "bad_omen", why);
    if let Some(omen) = ActiveEffect::named("trial_omen", 0, 18000 * (amp + 1)) {
        add_effect(e, omen, why, tick, &mut fx);
    }
    game.apply_effects(fx);
}
