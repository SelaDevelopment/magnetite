// Survival fields in the vanilla player data.

use super::effects::{self, ActiveEffect};
use super::{NextLife, PlayerState, SpawnPoint, set_meta, state};
use crate::game::GameEntity;
use magnetite_data::entity_data::entity;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::MetaValue;

fn float(tag: &Compound, key: &str) -> Option<f32> {
    match tag.get(key)? {
        Tag::Float(v) => Some(*v),
        Tag::Double(v) => Some(*v as f32),
        t => t.as_i64().map(|v| v as f32),
    }
}

fn int(tag: &Compound, key: &str) -> Option<i32> {
    tag.get(key)?.as_i64().map(|v| v as i32)
}

fn pos_of(tag: &Compound, key: &str) -> Option<[i32; 3]> {
    match tag.get(key)? {
        Tag::IntArray(v) if v.len() == 3 => Some([v[0], v[1], v[2]]),
        _ => None,
    }
}

/// Writes survival fields to vanilla player data.
pub(crate) fn save(player: &GameEntity, tag: &mut Compound) {
    let Some(p) = player.player() else {
        return;
    };
    let st = &p.survival;
    crate::gameevents::save_player(player, tag);
    tag.insert("Health".into(), Tag::Float(st.health));
    tag.insert("AbsorptionAmount".into(), Tag::Float(st.absorption));
    tag.insert("foodLevel".into(), Tag::Int(st.food));
    tag.insert("foodTickTimer".into(), Tag::Int(st.food_timer));
    tag.insert("foodSaturationLevel".into(), Tag::Float(st.saturation));
    tag.insert("foodExhaustionLevel".into(), Tag::Float(st.exhaustion));
    tag.insert("XpLevel".into(), Tag::Int(st.xp_level));
    tag.insert("XpP".into(), Tag::Float(st.xp_progress));
    tag.insert("XpTotal".into(), Tag::Int(st.xp_total));
    tag.insert("Score".into(), Tag::Int(st.score));
    tag.insert("Air".into(), Tag::Short(st.air as i16));
    tag.insert("Fire".into(), Tag::Short(st.fire_ticks as i16));
    tag.insert("TicksFrozen".into(), Tag::Int(st.frozen_ticks));
    tag.insert("fall_distance".into(), Tag::Double(player.fall_distance));
    tag.insert("HurtTime".into(), Tag::Short(st.hurt_time as i16));
    tag.insert("DeathTime".into(), Tag::Short(st.death_time as i16));
    tag.insert("SleepTimer".into(), Tag::Short(st.sleep_ticks as i16));
    let list: Vec<Tag> = st
        .effects
        .iter()
        .map(|f| Tag::Compound(f.to_nbt()))
        .collect();
    if !list.is_empty() {
        tag.insert("active_effects".into(), Tag::List(list));
    }
    // Changed bases and permanent modifiers are stored.
    let defaults = magnetite_entity::Attributes::player();
    let attrs: Vec<Tag> = st
        .attrs
        .all()
        .iter()
        .filter_map(|a| {
            let mods: Vec<Tag> = a
                .modifiers
                .iter()
                .filter(|m| st.attrs.is_permanent(a.name, &m.id))
                .map(|m| Tag::Compound(m.to_nbt()))
                .collect();
            if mods.is_empty() && (a.base - defaults.base(a.name)).abs() <= 1e-9 {
                return None;
            }
            let mut c = Compound::new();
            c.insert("id".into(), Tag::String(format!("minecraft:{}", a.name)));
            c.insert("base".into(), Tag::Double(a.base));
            if !mods.is_empty() {
                c.insert("modifiers".into(), Tag::List(mods));
            }
            Some(Tag::Compound(c))
        })
        .collect();
    if !attrs.is_empty() {
        tag.insert("attributes".into(), Tag::List(attrs));
    }
    if let Some(sp) = &st.spawn {
        let mut c = Compound::new();
        c.insert("pos".into(), Tag::IntArray(sp.pos.to_vec()));
        c.insert(
            "dimension".into(),
            Tag::String(crate::dimension::name(sp.dim).into()),
        );
        c.insert("yaw".into(), Tag::Float(sp.angle));
        c.insert("pitch".into(), Tag::Float(sp.pitch));
        c.insert("forced".into(), Tag::Byte(sp.forced as i8));
        tag.insert("respawn".into(), Tag::Compound(c));
    }
    if let Some((d, dim)) = st.last_death {
        let mut c = Compound::new();
        c.insert(
            "dimension".into(),
            Tag::String(crate::dimension::name(dim).into()),
        );
        c.insert("pos".into(), Tag::IntArray(d.to_vec()));
        tag.insert("LastDeathLocation".into(), Tag::Compound(c));
    }
}

/// Reads survival fields from vanilla player data.
pub(crate) fn load(player: &mut GameEntity, tag: &Compound) {
    crate::gameevents::load_player(player, tag);
    if let Some(v) = tag.get("fall_distance").and_then(Tag::as_f64) {
        player.fall_distance = v;
    }
    let Some(st) = state(player) else {
        return;
    };
    if let Some(Tag::List(list)) = tag.get("attributes") {
        for a in list.iter().filter_map(Tag::as_compound) {
            let id = a.get("id").and_then(Tag::as_str).unwrap_or("");
            if let Some(base) = a.get("base").and_then(Tag::as_f64) {
                st.attrs.set_base(id, base);
            }
            if let Some(Tag::List(mods)) = a.get("modifiers") {
                for m in mods.iter().filter_map(Tag::as_compound) {
                    if let Some(m) = magnetite_entity::Modifier::from_nbt(m) {
                        st.attrs.add_permanent_modifier(id, m);
                    }
                }
            }
        }
    }
    let mut loaded: Vec<ActiveEffect> = Vec::new();
    if let Some(Tag::List(list)) = tag.get("active_effects") {
        loaded.extend(list.iter().filter_map(magnetite_entity::saved_effect));
    }
    st.effects = loaded.clone();
    for f in &loaded {
        effects::apply_modifiers(player, f);
    }
    let Some(st) = state(player) else {
        return;
    };
    st.absorption = float(tag, "AbsorptionAmount").unwrap_or(0.0).max(0.0);
    st.food = int(tag, "foodLevel").unwrap_or(20).clamp(0, 20);
    st.food_timer = int(tag, "foodTickTimer").unwrap_or(0);
    st.saturation = float(tag, "foodSaturationLevel").unwrap_or(5.0).max(0.0);
    st.exhaustion = float(tag, "foodExhaustionLevel").unwrap_or(0.0).max(0.0);
    st.xp_level = int(tag, "XpLevel").unwrap_or(0).max(0);
    st.xp_progress = float(tag, "XpP").unwrap_or(0.0).clamp(0.0, 1.0);
    st.xp_total = int(tag, "XpTotal").unwrap_or(0).max(0);
    st.score = int(tag, "Score").unwrap_or(0);
    st.air = int(tag, "Air").unwrap_or(300);
    st.fire_ticks = int(tag, "Fire").unwrap_or(0).max(0);
    st.frozen_ticks = int(tag, "TicksFrozen").unwrap_or(0).max(0);
    st.hurt_time = int(tag, "HurtTime").unwrap_or(0);
    st.death_time = int(tag, "DeathTime").unwrap_or(0);
    st.sleep_ticks = int(tag, "SleepTimer").unwrap_or(0);
    let max = st.max_health();
    st.health = float(tag, "Health").unwrap_or(20.0).clamp(0.0, max);
    st.spawn = tag.get("respawn").and_then(Tag::as_compound).and_then(|c| {
        Some(SpawnPoint {
            dim: c
                .get("dimension")
                .and_then(Tag::as_str)
                .and_then(crate::dimension::from_name)
                .unwrap_or(0),
            pos: pos_of(c, "pos")?,
            // Worlds from before 1.21.9 only have an angle.
            angle: float(c, "yaw").or_else(|| float(c, "angle")).unwrap_or(0.0),
            pitch: float(c, "pitch").unwrap_or(0.0),
            forced: c
                .get("forced")
                .and_then(Tag::as_i64)
                .is_some_and(|v| v != 0),
        })
    });
    st.last_death = tag
        .get("LastDeathLocation")
        .and_then(Tag::as_compound)
        .and_then(|c| {
            let dim = c
                .get("dimension")
                .and_then(Tag::as_str)
                .and_then(crate::dimension::from_name)
                .unwrap_or(0);
            Some((pos_of(c, "pos")?, dim))
        });
    let dead = st.health <= 0.0;
    st.dead = dead;
    if dead {
        st.next_life = tag
            .get("bukkit")
            .and_then(Tag::as_compound)
            .and_then(next_life);
    } else {
        st.death_time = 0;
    }
    player.dead = dead;
    if dead {
        set_meta(player, entity::DATA_POSE.index, MetaValue::Pose(7));
    }
}

/// Saves the experience a dead player starts its next life with.
pub(crate) fn save_next_life(st: &PlayerState, bukkit: &mut Compound) {
    let Some(next) = st.next_life.filter(|_| st.dead) else {
        return;
    };
    bukkit.insert("keepLevel".into(), Tag::Byte(next.keep.into()));
    bukkit.insert("newExp".into(), Tag::Int(next.points));
    bukkit.insert("newLevel".into(), Tag::Int(next.level));
    bukkit.insert("newTotalExp".into(), Tag::Int(next.total));
}

fn next_life(bukkit: &Compound) -> Option<NextLife> {
    let read = |key: &str| int(bukkit, key);
    Some(NextLife {
        keep: read("keepLevel")? != 0,
        points: read("newExp").unwrap_or(0),
        level: read("newLevel").unwrap_or(0).max(0),
        total: read("newTotalExp").unwrap_or(0).max(0),
    })
}
