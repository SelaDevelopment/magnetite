use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::playsound::{dist2, vec3};
use crate::util::err;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::LevelParticles;
use magnetite_protocol::types::{ItemStackTemplate, Particle};
use serde_json::Value;

type R = Result<i32, CommandError>;

pub fn particle(c: &mut Ctx) -> R {
    let raw = c.arg("name").unwrap_or("");
    let (head, data) = match raw.find('{') {
        Some(i) => (
            &raw[..i],
            crate::snbt::parse_compound(&raw[i..])
                .map_err(|e| CommandError::from(tr("particle.invalidOptions", vec![text(e)])))?,
        ),
        None => (raw, Default::default()),
    };
    let name = crate::state::normalize(head);
    let kind = magnetite_data::registries::PARTICLE_TYPE
        .id(&name)
        .ok_or_else(|| CommandError::from(tr("particle.notFound", vec![text(&name)])))?;
    let options = crate::particle::particle_options(&name, &data)
        .map_err(|e| CommandError::from(tr("particle.invalidOptions", vec![text(e)])))?;
    let pos = vec3(c, "pos")?;
    let delta = match c.arg("delta") {
        Some(t) => crate::args::position(t, [0.0; 3], [0.0; 2], false)?,
        None => [0.0; 3],
    };
    let f = |a: &str, d: f32| c.arg(a).and_then(|s| s.parse().ok()).unwrap_or(d);
    let speed = f("speed", 0.0);
    let count: i32 = c.arg("count").and_then(|s| s.parse().ok()).unwrap_or(0);
    let force = c.lits().contains(&"force");
    let range = if force { 512.0 } else { 32.0 };
    let players = c.server.players();
    let mut n = 0;
    for p in players {
        if dist2(pos, p.pos) >= range * range {
            continue;
        }
        let packet = LevelParticles {
            particle: Particle {
                kind: kind as i32,
                options: options.clone(),
            },
            override_limiter: force,
            always_show: false,
            x: pos[0],
            y: pos[1],
            z: pos[2],
            x_dist: delta[0] as f32,
            y_dist: delta[1] as f32,
            z_dist: delta[2] as f32,
            x_max_speed: speed,
            y_max_speed: speed,
            z_max_speed: speed,
            count,
            randomization: 0,
        };
        c.server.cmd_mut().out.send(p.uuid, &packet);
        n += 1;
    }
    if n == 0 {
        return Err(err("commands.particle.failed"));
    }
    c.ok(tr("commands.particle.success", vec![text(&name)]), true);
    Ok(n)
}

fn color_of(t: &Tag, alpha: bool) -> Option<i32> {
    match t {
        Tag::List(l) if l.len() == if alpha { 4 } else { 3 } => {
            let f: Vec<f32> = l
                .iter()
                .map(|x| match x {
                    Tag::Float(f) => Some(*f),
                    Tag::Double(d) => Some(*d as f32),
                    o => o.as_i64().map(|v| v as f32),
                })
                .collect::<Option<_>>()?;
            let b = |v: f32| ((v * 255.0).round() as i32).clamp(0, 255);
            let (a, o) = if alpha { (b(f[0]), 1) } else { (255, 0) };
            let (r, g, bl) = (b(f[o]), b(f[o + 1]), b(f[o + 2]));
            let (a, r, g, bl) = if alpha {
                (b(f[3]), b(f[0]), b(f[1]), b(f[2]))
            } else {
                (a, r, g, bl)
            };
            Some((a << 24) | (r << 16) | (g << 8) | bl)
        }
        other => other.as_i64().map(|v| v as i32),
    }
}

fn float_of(t: &Tag) -> Option<f32> {
    match t {
        Tag::Float(f) => Some(*f),
        Tag::Double(d) => Some(*d as f32),
        o => o.as_i64().map(|v| v as f32),
    }
}

fn block_state(t: &Tag) -> Option<i32> {
    let (name, props): (String, Vec<(String, String)>) = match t {
        Tag::String(s) => (s.clone(), Vec::new()),
        Tag::Compound(c) => (
            c.get("Name")?.as_str()?.to_owned(),
            c.get("Properties")
                .and_then(Tag::as_compound)
                .map(|p| {
                    p.iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                        .collect()
                })
                .unwrap_or_default(),
        ),
        _ => return None,
    };
    let b = magnetite_data::blocks::by_name(&crate::state::normalize(&name))?;
    let vals: Vec<(&str, &str)> = props
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    b.state_with(&vals).map(|s| s as i32)
}

/// A particle from its form in data packs.
pub fn particle_of_json(v: &Value) -> Option<Particle> {
    let name = crate::state::normalize(v.get("type")?.as_str()?);
    let kind = magnetite_data::registries::PARTICLE_TYPE.id(&name)? as i32;
    let Tag::Compound(data) = crate::util::json_to_nbt(v) else {
        return None;
    };
    let options = particle_options(&name, &data).ok()?;
    Some(Particle { kind, options })
}

/// Particle options of a particle name and its saved style data.
pub fn particle_options(
    name: &str,
    data: &Compound,
) -> Result<magnetite_protocol::types::ParticleOptions, String> {
    use magnetite_protocol::types::{ParticleOptions as O, PositionSource};
    let bad = || format!("Failed to parse options for {name}");
    let get = |k: &str| data.get(k).ok_or_else(bad);
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    let scale = |data: &Compound| -> Result<f32, String> {
        let v = data.get("scale").and_then(float_of).ok_or_else(bad)?;
        if (0.01..=4.0).contains(&v) {
            Ok(v)
        } else {
            Err(bad())
        }
    };
    Ok(match n {
        "block" | "block_marker" | "falling_dust" | "dust_pillar" | "block_crumble" => {
            O::BlockState(block_state(get("block_state")?).ok_or_else(bad)?)
        }
        "dust" => O::Dust {
            color: color_of(get("color")?, false).ok_or_else(bad)?,
            scale: scale(data)?,
        },
        "dust_color_transition" => O::DustTransition {
            from: color_of(get("from_color")?, false).ok_or_else(bad)?,
            to: color_of(get("to_color")?, false).ok_or_else(bad)?,
            scale: scale(data)?,
        },
        "effect" | "instant_effect" => O::Spell {
            color: data
                .get("color")
                .map_or(Some(-1), |c| color_of(c, false))
                .ok_or_else(bad)?,
            power: data.get("power").and_then(float_of).unwrap_or(1.0),
        },
        "entity_effect" | "tinted_leaves" | "flash" => {
            O::Color(color_of(get("color")?, true).ok_or_else(bad)?)
        }
        "geyser" | "geyser_plume" => O::Geyser(
            get("water_blocks")?
                .as_i64()
                .filter(|v| *v > 0)
                .ok_or_else(bad)? as i32,
        ),
        "geyser_base" | "geyser_poof" => O::GeyserBase {
            water_blocks: get("water_blocks")?
                .as_i64()
                .filter(|v| *v > 0)
                .ok_or_else(bad)? as i32,
            burst_impulse_base: float_of(get("burst_impulse_base")?).ok_or_else(bad)?,
        },
        "dragon_breath" => O::Power(data.get("power").and_then(float_of).unwrap_or(1.0)),
        "current_down" => O::Power(
            float_of(get("radius")?)
                .filter(|r| *r >= 0.0)
                .ok_or_else(bad)?,
        ),
        "bubble_column_up" => O::Power(
            data.get("pop_chance")
                .map_or(Some(0.0), float_of)
                .filter(|p| (0.0..=1.0).contains(p))
                .ok_or_else(bad)?,
        ),
        "item" => {
            let mut saved = match get("item")? {
                Tag::Compound(c) => c.clone(),
                Tag::String(id) => Compound::from_iter([("id".into(), Tag::String(id.clone()))]),
                _ => return Err(bad()),
            };
            if let Some(Tag::String(id)) = saved.get_mut("id") {
                *id = crate::state::normalize(id);
            }
            let item = magnetite_entity::item_from_nbt(&saved).ok_or_else(bad)?;
            O::Item(ItemStackTemplate {
                item: item.item,
                count: item.count,
                components: item.components,
            })
        }
        "sculk_charge" => O::SculkCharge(float_of(get("roll")?).ok_or_else(bad)?),
        "shriek" => O::Shriek(get("delay")?.as_i64().ok_or_else(bad)? as i32),
        "trail" => {
            let Tag::List(t) = get("target")? else {
                return Err(bad());
            };
            let v: Vec<f64> = t
                .iter()
                .map(|x| float_of(x).map(f64::from))
                .collect::<Option<_>>()
                .ok_or_else(bad)?;
            if v.len() != 3 {
                return Err(bad());
            }
            O::Trail {
                x: v[0],
                y: v[1],
                z: v[2],
                color: color_of(get("color")?, false).ok_or_else(bad)?,
                duration: get("duration")?
                    .as_i64()
                    .filter(|d| *d > 0)
                    .ok_or_else(bad)? as i32,
            }
        }
        "vibration" => {
            let dest = get("destination")?.as_compound().ok_or_else(bad)?;
            let kind = dest.get("type").and_then(Tag::as_str).ok_or_else(bad)?;
            if kind != "minecraft:block" && kind != "block" {
                return Err(bad());
            }
            let Some(Tag::List(p)) = dest.get("pos") else {
                return Err(bad());
            };
            let v: Vec<i32> = p
                .iter()
                .filter_map(|x| x.as_i64().map(|v| v as i32))
                .collect();
            if v.len() != 3 {
                return Err(bad());
            }
            O::Vibration {
                source: PositionSource::Block(magnetite_protocol::types::BlockPos {
                    x: v[0],
                    y: v[1],
                    z: v[2],
                }),
                arrival_ticks: get("arrival_in_ticks")?.as_i64().ok_or_else(bad)? as i32,
            }
        }
        _ => O::None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_protocol::types::ParticleOptions;
    use serde_json::json;

    #[test]
    fn data_pack_particles_keep_their_options() {
        let dust = json!({"type": "dust", "color": [1.0, 0.0, 0.0], "scale": 2.0});
        let dust = particle_of_json(&dust).expect("dust").options;
        assert!(matches!(dust, ParticleOptions::Dust { scale, .. } if scale == 2.0));
        let item = json!({"type": "minecraft:item", "item": {"id": "stone",
            "components": {"minecraft:max_stack_size": 3}}});
        let item = particle_of_json(&item).expect("an item").options;
        assert!(matches!(item, ParticleOptions::Item(i) if i.components.added.len() == 1));
        let soul = particle_of_json(&json!({"type": "minecraft:soul"})).expect("a soul");
        assert_eq!(soul.options, ParticleOptions::None);
        assert!(particle_of_json(&json!({"type": "minecraft:dust"})).is_none());
    }
}
