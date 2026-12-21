// Effect, experience, damage and attribute requests from commands.

use super::effects::{self, ActiveEffect};
use super::{Hit, Striker, state, xp};
use crate::game::Game;
use magnetite_command::SurvivalOp;
use magnetite_command::dispatch::CommandError;
use magnetite_command::lang::{text, tr};
use magnetite_entity::{DamageSource, Modifier, Vec3};

fn fail(key: &str) -> CommandError {
    tr(key, vec![]).into()
}

fn entity_failed(name: &str) -> CommandError {
    tr("commands.attribute.failed.entity", vec![text(name)]).into()
}

/// Kills a player like the kill command.
pub(crate) fn kill_player(game: &mut Game, id: i32) -> bool {
    let tick = game.tick;
    let Some(e) = game.entities.get_mut(id) else {
        return false;
    };
    if !e.is_player() || e.dead {
        return false;
    }
    let mut fx = Vec::new();
    super::hurt(
        e,
        Hit {
            src: DamageSource::generic_kill(),
            amount: f32::MAX,
            attacker: None,
            tick,
        },
        &mut fx,
    );
    game.apply_effects(fx);
    true
}

/// Ends the life of a player whose health a plugin took.
pub(crate) fn end_life(game: &mut Game, id: i32, src: &DamageSource) {
    let tick = game.tick;
    let attacker = super::Striker::behind(&game.world.cmd.scoreboard, &mut game.entities, src);
    let Some(e) = game.entities.get_mut(id) else {
        return;
    };
    if !e.is_player() || e.dead {
        return;
    }
    let hit = Hit {
        src: *src,
        amount: 0.0,
        attacker,
        tick,
    };
    let mut fx = Vec::new();
    super::death::die(e, &hit, true, &mut fx);
    game.apply_effects(fx);
}

/// Carries out one request.
pub(crate) fn run(game: &mut Game, op: SurvivalOp) -> Result<f64, CommandError> {
    let tick = game.tick;
    match op {
        SurvivalOp::EffectGive {
            target,
            effect,
            duration,
            amplifier,
            hide,
            source,
        } => {
            // Mobs take effects too.
            if game.entities.get(target).is_some_and(|e| e.mob().is_some()) {
                let Some(id) = magnetite_data::registries::MOB_EFFECT.id(&effect) else {
                    return Err(fail("commands.effect.give.failed"));
                };
                let spec = magnetite_entity::EffectSpec {
                    effect: id as i32,
                    amplifier,
                    duration,
                    ambient: false,
                    visible: !hide,
                    icon: true,
                    hidden: None,
                };
                let given = crate::vehicles::potions::apply_effect(
                    game,
                    magnetite_entity::EffectApply {
                        target,
                        spec,
                        scale: 1.0,
                        source,
                        origin: None,
                        cause: magnetite_entity::entity_events::cause::COMMAND,
                    },
                );
                return Ok(f64::from(given));
            }
            let Some(e) = game
                .entities
                .get_mut(target)
                .filter(|e| e.is_player() && !e.dead)
            else {
                return Ok(0.0);
            };
            let Some(mut a) = ActiveEffect::named(&effect, amplifier, duration) else {
                return Err(fail("commands.effect.give.failed"));
            };
            a.visible = !hide;
            let mut fx = Vec::new();
            let why = magnetite_entity::entity_events::EffectCause::by(
                magnetite_entity::entity_events::cause::COMMAND,
                source,
            );
            let ok = effects::add_effect(e, a, why, tick, &mut fx);
            game.apply_effects(fx);
            Ok(f64::from(ok))
        }
        SurvivalOp::EffectClear { target, effect } => {
            if let Some(e) = game.entities.get_mut(target).filter(|e| e.mob().is_some()) {
                let why = magnetite_entity::entity_events::EffectCause::of(
                    magnetite_entity::entity_events::cause::COMMAND,
                );
                return Ok(match effect {
                    Some(name) => f64::from(e.remove_mob_effect_by(&name, why)),
                    None => e.clear_mob_effects_by(why) as f64,
                });
            }
            let Some(e) = game.entities.get_mut(target).filter(|e| e.is_player()) else {
                return Ok(0.0);
            };
            let why = magnetite_entity::entity_events::EffectCause::of(
                magnetite_entity::entity_events::cause::COMMAND,
            );
            Ok(match effect {
                Some(name) => f64::from(effects::remove_effect(e, &name, why)),
                None => effects::clear_effects(e, why) as f64,
            })
        }
        SurvivalOp::XpAdd {
            target,
            amount,
            levels,
        } => {
            let Some(e) = game.entities.get_mut(target).filter(|e| e.is_player()) else {
                return Err(fail("argument.player.entities"));
            };
            let mut fx = Vec::new();
            if levels {
                xp::give_levels(e, amount, tick, &mut fx);
            } else {
                xp::give_experience_points(e, amount, tick, &mut fx);
            }
            game.apply_effects(fx);
            Ok(amount as f64)
        }
        SurvivalOp::XpSet {
            target,
            amount,
            levels,
        } => {
            let Some(e) = game.entities.get_mut(target).filter(|e| e.is_player()) else {
                return Err(fail("argument.player.entities"));
            };
            if levels {
                xp::set_levels(e, amount);
            } else {
                let need = state(e).map_or(7, |s| xp::needed(s.xp_level));
                if amount > need {
                    return Err(fail("commands.experience.set.points.invalid"));
                }
                xp::set_points(e, amount);
            }
            Ok(amount as f64)
        }
        SurvivalOp::XpQuery { target, levels } => {
            let Some(e) = game.entities.get_mut(target).filter(|e| e.is_player()) else {
                return Err(fail("argument.player.entities"));
            };
            let st = state(e).ok_or_else(|| fail("argument.player.entities"))?;
            Ok(if levels {
                st.xp_level as f64
            } else {
                (st.xp_progress * xp::needed(st.xp_level) as f32).floor() as f64
            })
        }
        SurvivalOp::Damage {
            target,
            amount,
            damage_type,
            by,
            cause,
            at,
        } => {
            let mut src = DamageSource::named(&damage_type);
            let attacker = cause.or(by);
            let origin = at.map(Vec3::from_array).or_else(|| {
                by.or(cause).and_then(|a| {
                    game.entities
                        .published(a)
                        .map(|p| p.read())
                        .map(|s| Vec3::new(s.x, s.y, s.z))
                })
            });
            if let Some(a) = attacker {
                let by_player = game.views.contains_key(&a);
                src = src.caused_by(a, origin.unwrap_or(Vec3::ZERO), by_player);
                if origin.is_none() {
                    src.source_pos = None;
                }
            } else {
                src.source_pos = origin;
            }
            let src = crate::kills::with_tamer(&mut game.entities, src);
            let name = Striker::behind(&game.world.cmd.scoreboard, &mut game.entities, &src);
            let Some(e) = game.entities.get_mut(target) else {
                return Ok(0.0);
            };
            let mut fx = Vec::new();
            let hit = if e.is_player() {
                super::hurt(
                    e,
                    Hit {
                        src,
                        amount,
                        attacker: name,
                        tick,
                    },
                    &mut fx,
                )
            } else {
                e.hurt(&src, amount, tick, &mut fx)
            };
            game.apply_effects(fx);
            Ok(f64::from(hit))
        }
        SurvivalOp::AttributeGet {
            target,
            attribute,
            base,
            modifier,
        } => with_attrs(game, target, &attribute, |a, name| match modifier {
            Some(id) => a
                .modifier(name, &id)
                .ok_or_else(|| tr("commands.attribute.failed.no_modifier", vec![text(&id)]).into()),
            None if base => Ok(a.base(name)),
            None => Ok(a.value(name)),
        }),
        SurvivalOp::AttributeSetBase {
            target,
            attribute,
            value,
        } => with_attrs(game, target, &attribute, |a, name| {
            let v = value.unwrap_or_else(|| magnetite_entity::Attributes::player().base(name));
            a.set_base(name, v);
            Ok(v)
        }),
        SurvivalOp::AttributeAddModifier {
            target,
            attribute,
            id,
            value,
            op,
        } => with_attrs(game, target, &attribute, |a, name| {
            if a.modifier(name, &id).is_some() {
                return Err(tr(
                    "commands.attribute.failed.modifier_already_present",
                    vec![text(&id)],
                )
                .into());
            }
            // The command adds a permanent modifier.
            a.add_permanent_modifier(
                name,
                Modifier {
                    id: id.clone(),
                    amount: value,
                    op,
                },
            );
            Ok(value)
        }),
        SurvivalOp::AttributeRemoveModifier {
            target,
            attribute,
            id,
        } => with_attrs(game, target, &attribute, |a, name| {
            if a.remove_modifier(name, &id) {
                Ok(1.0)
            } else {
                Err(tr("commands.attribute.failed.no_modifier", vec![text(&id)]).into())
            }
        }),
    }
}

fn with_attrs(
    game: &mut Game,
    target: i32,
    attribute: &str,
    f: impl FnOnce(&mut magnetite_entity::Attributes, &str) -> Result<f64, CommandError>,
) -> Result<f64, CommandError> {
    let name = attribute
        .strip_prefix("minecraft:")
        .unwrap_or(attribute)
        .to_owned();
    let Some(e) = game.entities.get_mut(target) else {
        return Err(entity_failed("entity"));
    };
    let Some(st) = state(e) else {
        return Err(entity_failed("entity"));
    };
    if !st.attrs.has(&name) {
        return Err(tr(
            "commands.attribute.failed.no_attribute",
            vec![text("entity"), text(&name)],
        )
        .into());
    }
    f(&mut st.attrs, &name)
}
