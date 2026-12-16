// What puffer fish and elder guardians do to players.

use crate::combat::{allied, hurt_player};
use crate::game::Game;
use crate::survival::damage::mode_of;
use crate::survival::effects::effect_of;
use crate::vehicles::potions::apply_effect;
use magnetite_command::GameMode;
use magnetite_data::registries::MOB_EFFECT;
use magnetite_entity::entity_events::cause;
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_entity::{DamageSource, EffectApply, EffectSpec};
use magnetite_protocol::packets::play::GameEvent;

/// Game event that plays the sting of a puffer fish.
const STING: u8 = 9;
/// Game event that shows the face of an elder guardian.
const GUARDIAN_FACE: u8 = 10;
/// How far an elder guardian reaches.
const CURSE_RANGE: f64 = 50.0;
/// Ticks and level of its mining fatigue.
const CURSE_TICKS: i32 = 6000;
const CURSE_LEVEL: i32 = 2;
/// A curse with fewer ticks left is renewed.
const CURSE_RENEW: i32 = 1200;

// An effect a mob puts on an entity.
fn effect(name: &str, (ticks, level): (i32, i32), from: i32, target: i32) -> Option<EffectApply> {
    Some(EffectApply {
        target,
        spec: EffectSpec {
            effect: MOB_EFFECT.id(name)? as i32,
            amplifier: level,
            duration: ticks,
            ambient: false,
            visible: true,
            icon: true,
            hidden: None,
        },
        scale: 1.0,
        source: Some(from),
        origin: Some(from),
        cause: cause::ATTACK,
    })
}

impl Game {
    /// A puffed up puffer fish stings what touches it.
    pub(crate) fn sting(&mut self, fish: i32, target: i32, state: i32) {
        let Some(f) = self.entities.get(fish).filter(|f| f.is_alive()) else {
            return;
        };
        let silent = f.is_silent();
        let src = DamageSource::mob_attack(fish, f.pos);
        let damage = (1 + state) as f32;
        let player = self.views.contains_key(&target);
        let hurt = if player {
            hurt_player(self, target, src, damage)
        } else {
            self.hurt_entity_hit(target, src, damage)
        };
        if !hurt {
            return;
        }
        if let Some(v) = self.views.get(&target).filter(|_| !silent) {
            v.link.send(&GameEvent {
                event: STING,
                param: 0.0,
            });
        }
        if let Some(poison) = effect("poison", (60 * state, 0), fish, target) {
            apply_effect(self, poison);
        }
        if !player && let Some(f) = self.entities.get_mut(fish) {
            let mut fx = Vec::new();
            f.play_sound("minecraft:entity.puffer_fish.sting", 1.0, 1.0, &mut fx);
            self.apply_effects(fx);
        }
    }

    // True for a player an elder guardian curses.
    fn cursable(&self, elder: i32, id: i32) -> bool {
        // Safe because nothing ticks entities while the commit phase runs.
        let (elder, p) = unsafe {
            (
                self.entities.get_shared(elder),
                self.entities.get_shared(id),
            )
        };
        let (Some(elder), Some(p)) = (elder, p) else {
            return false;
        };
        let renews = effect_of(p, "mining_fatigue")
            .is_none_or(|f| f.amplifier < CURSE_LEVEL || (0..CURSE_RENEW).contains(&f.duration));
        renews
            && p.is_alive()
            && matches!(mode_of(p), GameMode::Survival | GameMode::Adventure)
            && p.pos.distance_sqr(elder.pos) < CURSE_RANGE * CURSE_RANGE
            && !allied(Some(&self.world.cmd.scoreboard), elder, p)
    }

    /// An elder guardian gives mining fatigue to the players around it.
    pub(crate) fn elder_curse(&mut self, mob: i32) {
        let Some(elder) = self.entities.get(mob).filter(|e| e.is_alive()) else {
            return;
        };
        let (kind, at) = (elder.kind.name, elder.pos.to_array());
        let param = if elder.is_silent() { 0.0 } else { 1.0 };
        let mut players: Vec<i32> = self.views.keys().copied().collect();
        players.retain(|&id| self.cursable(mob, id));
        for id in players {
            let stopped = hooks::cancelled(ids::ELDER_CURSE, |p| {
                p.entity(mob, kind, at).int(id);
            });
            if stopped {
                continue;
            }
            let curse = effect("mining_fatigue", (CURSE_TICKS, CURSE_LEVEL), mob, id);
            if let Some(curse) = curse {
                apply_effect(self, curse);
            }
            if let Some(v) = self.views.get(&id) {
                v.link.send(&GameEvent {
                    event: GUARDIAN_FACE,
                    param,
                });
            }
        }
    }
}
