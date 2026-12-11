// Survival fields in the vanilla player data.

use super::effects::{self, ActiveEffect};
use super::{SpawnPoint, state};
use crate::game::GameEntity;
use magnetite_data::registries::MOB_EFFECT;
use magnetite_nbt::{Compound, Tag};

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
        .map(|f| {
            let mut c = Compound::new();
            c.insert("id".into(), Tag::String(format!("minecraft:{}", f.name())));
            c.insert("amplifier".into(), Tag::Byte(f.amplifier as i8));
            c.insert("duration".into(), Tag::Int(f.duration));
            c.insert("ambient".into(), Tag::Byte(f.ambient as i8));
            c.insert("show_particles".into(), Tag::Byte(f.visible as i8));
            c.insert("show_icon".into(), Tag::Byte(f.icon as i8));
            Tag::Compound(c)
        })
        .collect();
    if !list.is_empty() {
        tag.insert("active_effects".into(), Tag::List(list));
    }
    // Changed bases and permanent modifiers are stored, effects and gear restore their own.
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
        c.insert("angle".into(), Tag::Float(sp.angle));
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
    if let Some(v) = float(tag, "fall_distance") {
        player.fall_distance = v as f64;
    }
    if let Some(Tag::Double(v)) = tag.get("fall_distance") {
        player.fall_distance = *v;
    }
    let Some(st) = state(player) else {
        return;
    };
    if let Some(Tag::List(list)) = tag.get("attributes") {
        for a in list.iter().filter_map(Tag::as_compound) {
            let id = a.get("id").and_then(Tag::as_str).unwrap_or("");
            match a.get("base") {
                Some(Tag::Double(base)) => st.attrs.set_base(id, *base),
                Some(Tag::Float(base)) => st.attrs.set_base(id, f64::from(*base)),
                _ => false,
            };
            if let Some(Tag::List(mods)) = a.get("modifiers") {
                for m in mods.iter().filter_map(Tag::as_compound) {
                    if let Some(m) = magnetite_entity::Modifier::from_nbt(m) {
                        st.attrs.add_permanent_modifier(id, m);
                    }
                }
            }
        }
    }
    let mut loaded = Vec::new();
    if let Some(Tag::List(list)) = tag.get("active_effects") {
        for c in list.iter().filter_map(Tag::as_compound) {
            let Some(id) = c
                .get("id")
                .and_then(Tag::as_str)
                .and_then(|n| MOB_EFFECT.id(n))
            else {
                continue;
            };
            let flag = |k: &str, d: bool| c.get(k).and_then(Tag::as_i64).map_or(d, |v| v != 0);
            loaded.push(ActiveEffect {
                id: id as i32,
                amplifier: int(c, "amplifier").unwrap_or(0).clamp(0, 255),
                duration: int(c, "duration").unwrap_or(0),
                ambient: flag("ambient", false),
                visible: flag("show_particles", true),
                icon: flag("show_icon", true),
            });
        }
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
            angle: float(c, "angle").unwrap_or(0.0),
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
    // A dead player in old data comes back alive, the death screen cannot survive a restart.
    if st.health <= 0.0 {
        st.health = max;
    }
}
