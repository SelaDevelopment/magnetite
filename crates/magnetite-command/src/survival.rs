// The effect, experience, damage and attribute commands.

use crate::args;
use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::num;
use magnetite_text::Component;

/// A survival request the game carries out for a command.
#[derive(Debug, Clone, PartialEq)]
pub enum SurvivalOp {
    /// Gives an effect, duration in ticks or minus one for infinite.
    EffectGive {
        /// Target entity.
        target: i32,
        /// Effect name.
        effect: String,
        /// Duration in ticks.
        duration: i32,
        /// Level minus one.
        amplifier: i32,
        /// Hides particles.
        hide: bool,
    },
    /// Clears one effect or all, answers with the count cleared.
    EffectClear {
        /// Target entity.
        target: i32,
        /// Effect name or every effect.
        effect: Option<String>,
    },
    /// Adds experience points or levels.
    XpAdd {
        /// Target player.
        target: i32,
        amount: i32,
        /// Levels instead of points.
        levels: bool,
    },
    /// Sets experience points or levels.
    XpSet {
        /// Target player.
        target: i32,
        amount: i32,
        /// Levels instead of points.
        levels: bool,
    },
    /// Reads levels or points.
    XpQuery {
        /// Target player.
        target: i32,
        /// Levels instead of points.
        levels: bool,
    },
    /// Hurts an entity.
    Damage {
        /// Target entity.
        target: i32,
        /// Damage amount.
        amount: f32,
        /// Damage type name.
        damage_type: String,
        /// Direct attacker.
        by: Option<i32>,
        /// Causing entity.
        cause: Option<i32>,
        /// Source position.
        at: Option<[f64; 3]>,
    },
    /// Reads an attribute value, base value or modifier value.
    AttributeGet {
        /// Target entity.
        target: i32,
        /// Attribute name.
        attribute: String,
        /// Base value instead of the final value.
        base: bool,
        /// Modifier id to read.
        modifier: Option<String>,
    },
    /// Sets or resets the base value, none resets.
    AttributeSetBase {
        /// Target entity.
        target: i32,
        /// Attribute name.
        attribute: String,
        /// New base, none for the default.
        value: Option<f64>,
    },
    /// Adds a modifier, operation zero to two.
    AttributeAddModifier {
        /// Target entity.
        target: i32,
        /// Attribute name.
        attribute: String,
        /// Modifier id.
        id: String,
        /// Amount.
        value: f64,
        /// Operation.
        op: u8,
    },
    /// Removes a modifier.
    AttributeRemoveModifier {
        /// Target entity.
        target: i32,
        /// Attribute name.
        attribute: String,
        /// Modifier id.
        id: String,
    },
}

fn effect_name(raw: &str) -> String {
    let n = raw.strip_prefix("minecraft:").unwrap_or(raw);
    format!("minecraft:{n}")
}

fn effect_component(raw: &str) -> Component {
    tr(
        &format!("effect.{}", effect_name(raw).replace(':', ".")),
        vec![],
    )
}

fn attr_component(raw: &str) -> Component {
    let n = raw.strip_prefix("minecraft:").unwrap_or(raw);
    tr(&format!("attribute.name.{n}"), vec![])
}

fn fmt(v: f64) -> Component {
    if v.fract() == 0.0 && v.abs() < 1.0e15 {
        text(format!("{}", v as i64))
    } else {
        text(format!("{v}"))
    }
}

/// The effect command.
pub fn effect(c: &mut Ctx) -> Result<i32, CommandError> {
    let targets = c.targets("targets", false, false)?;
    if c.has("clear") {
        let eff = c.arg("effect").map(effect_name);
        let mut cleared = 0;
        let mut last = String::new();
        for t in &targets {
            let n = c.server.survival(SurvivalOp::EffectClear {
                target: t.id,
                effect: eff.clone(),
            })?;
            if n > 0.0 {
                cleared += 1;
                last = t.name.clone();
            }
        }
        if cleared == 0 {
            let key = if eff.is_some() {
                "commands.effect.clear.specific.failed"
            } else {
                "commands.effect.clear.everything.failed"
            };
            return Err(tr(key, vec![]).into());
        }
        let msg = match (&eff, cleared) {
            (Some(e), 1) => tr(
                "commands.effect.clear.specific.success.single",
                vec![effect_component(e), text(&last)],
            ),
            (Some(e), n) => tr(
                "commands.effect.clear.specific.success.multiple",
                vec![effect_component(e), num(n)],
            ),
            (None, 1) => tr(
                "commands.effect.clear.everything.success.single",
                vec![text(&last)],
            ),
            (None, n) => tr(
                "commands.effect.clear.everything.success.multiple",
                vec![num(n)],
            ),
        };
        c.ok(msg, true);
        return Ok(cleared);
    }
    let raw = c.arg("effect").unwrap_or("");
    let effect = effect_name(raw);
    let infinite = c.has("infinite");
    let seconds: i32 = if infinite {
        0
    } else {
        c.arg("seconds").and_then(|s| s.parse().ok()).unwrap_or(30)
    };
    let amplifier: i32 = c
        .arg("amplifier")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
        .clamp(0, 255);
    let hide = c.arg("hideParticles") == Some("true");
    let instant = matches!(
        effect.as_str(),
        "minecraft:instant_health" | "minecraft:instant_damage"
    );
    let duration = if infinite {
        -1
    } else if instant {
        seconds
    } else {
        seconds.saturating_mul(20)
    };
    let mut applied = 0;
    let mut last = String::new();
    for t in &targets {
        let n = c.server.survival(SurvivalOp::EffectGive {
            target: t.id,
            effect: effect.clone(),
            duration,
            amplifier,
            hide,
        })?;
        if n > 0.0 {
            applied += 1;
            last = t.name.clone();
        }
    }
    if applied == 0 {
        return Err(tr("commands.effect.give.failed", vec![]).into());
    }
    let shown = if infinite { text("-1") } else { num(seconds) };
    let msg = if applied == 1 {
        tr(
            "commands.effect.give.success.single",
            vec![effect_component(&effect), text(&last), shown],
        )
    } else {
        tr(
            "commands.effect.give.success.multiple",
            vec![effect_component(&effect), num(applied), shown],
        )
    };
    c.ok(msg, true);
    Ok(applied)
}

// Targets that are players, since a plain self selector is not known to be one.
fn player_targets(c: &Ctx, single: bool) -> Result<Vec<crate::selector::Target>, CommandError> {
    let mut found = c.targets("target", false, single)?;
    found.retain(|t| t.is_player());
    if found.is_empty() {
        return Err(tr("argument.player.entities", vec![]).into());
    }
    Ok(found)
}

/// The experience command, also reached through xp.
pub fn experience(c: &mut Ctx) -> Result<i32, CommandError> {
    let levels = c.has("levels");
    let kind = if levels { "levels" } else { "points" };
    if c.has("query") {
        let t = player_targets(c, true)?.remove(0);
        let v = c.server.survival(SurvivalOp::XpQuery {
            target: t.id,
            levels,
        })? as i32;
        c.ok(
            tr(
                &format!("commands.experience.query.{kind}"),
                vec![text(&t.name), num(v)],
            ),
            false,
        );
        return Ok(v);
    }
    let targets = player_targets(c, false)?;
    let amount: i32 = c.arg("amount").and_then(|s| s.parse().ok()).unwrap_or(0);
    let adding = c.has("add");
    let mut done = 0;
    for t in &targets {
        let op = if adding {
            SurvivalOp::XpAdd {
                target: t.id,
                amount,
                levels,
            }
        } else {
            SurvivalOp::XpSet {
                target: t.id,
                amount,
                levels,
            }
        };
        match c.server.survival(op) {
            Ok(_) => done += 1,
            Err(e) => {
                if done == 0 {
                    return Err(e);
                }
            }
        }
    }
    if done == 0 {
        return Err(tr("commands.experience.set.points.invalid", vec![]).into());
    }
    let verb = if adding { "add" } else { "set" };
    let msg = if targets.len() == 1 {
        tr(
            &format!("commands.experience.{verb}.{kind}.success.single"),
            vec![num(amount), text(&targets[0].name)],
        )
    } else {
        tr(
            &format!("commands.experience.{verb}.{kind}.success.multiple"),
            vec![num(amount), num(targets.len())],
        )
    };
    c.ok(msg, true);
    Ok(targets.len() as i32)
}

/// The damage command.
pub fn damage(c: &mut Ctx) -> Result<i32, CommandError> {
    let target = c.targets("target", false, true)?.remove(0);
    let amount: f32 = c.arg("amount").and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let kind = c
        .arg("damageType")
        .map_or_else(|| "minecraft:generic".to_owned(), effect_name);
    let by = if c.has("by") {
        Some(c.targets("entity", false, true)?.remove(0).id)
    } else {
        None
    };
    let cause = if c.has("from") {
        Some(c.targets("cause", false, true)?.remove(0).id)
    } else {
        None
    };
    let at = match c.arg("location") {
        Some(p) => Some(args::position(p, c.source.pos, c.source.rot, false)?),
        None => None,
    };
    let hit = c.server.survival(SurvivalOp::Damage {
        target: target.id,
        amount,
        damage_type: kind,
        by,
        cause,
        at,
    })?;
    if hit == 0.0 {
        return Err(tr("commands.damage.failed", vec![]).into());
    }
    c.ok(
        tr(
            "commands.damage.success",
            vec![fmt(amount as f64), text(&target.name)],
        ),
        true,
    );
    Ok(1)
}

/// The attribute command.
pub fn attribute(c: &mut Ctx) -> Result<i32, CommandError> {
    let target = c.targets("target", false, true)?.remove(0);
    let attr = c.arg("attribute").map(effect_name).unwrap_or_default();
    let attr_text = attr_component(&attr);
    let scale: f64 = c.arg("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
    if c.has("modifier") {
        let id = c.arg("id").map(effect_name).unwrap_or_default();
        if c.has("add") {
            let op = if c.has("add_multiplied_base") {
                1
            } else if c.has("add_multiplied_total") {
                2
            } else {
                0
            };
            let value: f64 = c.arg("value").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            c.server.survival(SurvivalOp::AttributeAddModifier {
                target: target.id,
                attribute: attr,
                id: id.clone(),
                value,
                op,
            })?;
            c.ok(
                tr(
                    "commands.attribute.modifier.add.success",
                    vec![text(&id), attr_text, text(&target.name)],
                ),
                true,
            );
            return Ok(1);
        }
        if c.has("remove") {
            c.server.survival(SurvivalOp::AttributeRemoveModifier {
                target: target.id,
                attribute: attr,
                id: id.clone(),
            })?;
            c.ok(
                tr(
                    "commands.attribute.modifier.remove.success",
                    vec![text(&id), attr_text, text(&target.name)],
                ),
                true,
            );
            return Ok(1);
        }
        let v = c.server.survival(SurvivalOp::AttributeGet {
            target: target.id,
            attribute: attr,
            base: false,
            modifier: Some(id.clone()),
        })?;
        c.ok(
            tr(
                "commands.attribute.modifier.value.get.success",
                vec![text(&id), attr_text, text(&target.name), fmt(v)],
            ),
            false,
        );
        return Ok((v * scale) as i32);
    }
    if c.has("base") {
        if c.has("set") || c.has("reset") {
            let value = if c.has("set") {
                c.arg("value").and_then(|s| s.parse().ok())
            } else {
                None
            };
            let v = c.server.survival(SurvivalOp::AttributeSetBase {
                target: target.id,
                attribute: attr,
                value,
            })?;
            let key = if c.has("set") {
                "commands.attribute.base_value.set.success"
            } else {
                "commands.attribute.base_value.reset.success"
            };
            c.ok(tr(key, vec![attr_text, text(&target.name), fmt(v)]), true);
            return Ok(1);
        }
        let v = c.server.survival(SurvivalOp::AttributeGet {
            target: target.id,
            attribute: attr,
            base: true,
            modifier: None,
        })?;
        c.ok(
            tr(
                "commands.attribute.base_value.get.success",
                vec![attr_text, text(&target.name), fmt(v)],
            ),
            false,
        );
        return Ok((v * scale) as i32);
    }
    let v = c.server.survival(SurvivalOp::AttributeGet {
        target: target.id,
        attribute: attr,
        base: false,
        modifier: None,
    })?;
    c.ok(
        tr(
            "commands.attribute.value.get.success",
            vec![attr_text, text(&target.name), fmt(v)],
        ),
        false,
    );
    Ok((v * scale) as i32)
}
