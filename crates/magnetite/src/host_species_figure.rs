// Mannequin properties, the wither boss bar and the armor stand move switch, for Paper methods.

use super::Val;
use crate::game::GameEntity;
use magnetite_data::entity_data::{avatar, mannequin};
use magnetite_entity::mob::BossBar;
use magnetite_protocol::types::{
    GameProfile, MetaValue, PartialProfile, ProfileData, Property, ResolvableProfile, SkinPatch,
};
use magnetite_text::Component;
use serde_json::{Map, Value, json};

fn kind(e: &GameEntity) -> &'static str {
    e.kind.name.trim_start_matches("minecraft:")
}

/// A profile as JSON with the field names of the ResolvableProfile codec and the id as text.
pub(crate) fn profile_json(p: &ResolvableProfile) -> Value {
    let mut out = Map::new();
    let (name, id, props) = match &p.profile {
        ProfileData::Full(g) => (Some(g.name.clone()), Some(g.id), g.properties.as_slice()),
        ProfileData::Partial(g) => (g.name.clone(), g.id, g.properties.as_slice()),
    };
    if let Some(n) = name {
        out.insert("name".into(), json!(n));
    }
    if let Some(u) = id {
        out.insert("id".into(), json!(u.to_string()));
    }
    if !props.is_empty() {
        let list: Vec<Value> = props
            .iter()
            .map(|p| match &p.signature {
                Some(s) => json!({"name": p.name, "value": p.value, "signature": s}),
                None => json!({"name": p.name, "value": p.value}),
            })
            .collect();
        out.insert("properties".into(), Value::Array(list));
    }
    for (k, v) in [
        ("texture", &p.skin.body),
        ("cape", &p.skin.cape),
        ("elytra", &p.skin.elytra),
    ] {
        if let Some(v) = v {
            out.insert(k.into(), json!(v));
        }
    }
    if let Some(slim) = p.skin.slim {
        out.insert("model".into(), json!(if slim { "slim" } else { "wide" }));
    }
    Value::Object(out)
}

/// A profile from its JSON form, full when it has a name, an id and properties, like the codec.
pub(crate) fn profile_of(text: &str) -> Option<ResolvableProfile> {
    let v: Value = serde_json::from_str(text).ok()?;
    let o = v.as_object()?;
    let s = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_owned);
    let name = s("name").filter(|n| n.len() <= 16);
    let id = match s("id") {
        Some(t) => Some(uuid::Uuid::parse_str(&t).ok()?),
        None => None,
    };
    let mut properties = Vec::new();
    for p in o
        .get("properties")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
    {
        let field = |k: &str| p.get(k).and_then(Value::as_str).map(str::to_owned);
        properties.push(Property {
            name: field("name")?,
            value: field("value")?,
            signature: field("signature"),
        });
    }
    let profile = match (&name, id) {
        (Some(n), Some(id)) if !properties.is_empty() => ProfileData::Full(GameProfile {
            id,
            name: n.clone(),
            properties,
        }),
        _ => ProfileData::Partial(PartialProfile {
            name,
            id,
            properties,
        }),
    };
    Some(ResolvableProfile {
        profile,
        skin: SkinPatch {
            body: s("texture"),
            cape: s("cape"),
            elytra: s("elytra"),
            slim: s("model").map(|m| m == "slim"),
        },
    })
}

fn bar(e: &GameEntity) -> Option<&BossBar> {
    if kind(e) != "wither" {
        return None;
    }
    e.mob()?.x.boss.as_deref().map(|b| &b.bar)
}

fn bar_mut(e: &mut GameEntity) -> Option<&mut BossBar> {
    if kind(e) != "wither" {
        return None;
    }
    e.mob_mut()?.x.boss.as_deref_mut().map(|b| &mut b.bar)
}

/// True for the boss bar properties, which the bar sync sends on at once.
pub(crate) fn is_bar(key: &str) -> bool {
    key.starts_with("bar_")
}

/// Reads a mannequin or wither bar property, none when the entity has no such property.
pub(super) fn read(e: &GameEntity, key: &str) -> Option<Val> {
    if is_bar(key) {
        let b = bar(e)?;
        return Some(match key {
            "bar_title" => Val::Text(b.name.to_json().to_string()),
            "bar_color" => Val::Long(i64::from(b.color)),
            "bar_style" => Val::Long(i64::from(b.overlay)),
            "bar_flags" => Val::Long(i64::from(b.flags)),
            "bar_progress" => Val::Double(f64::from(b.progress)),
            "bar_visible" => Val::Long(i64::from(b.visible)),
            "bar_players" => Val::Text(
                b.players
                    .iter()
                    .map(i32::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            _ => return None,
        });
    }
    if key == "can_move" && kind(e) == "armor_stand" {
        return Some(Val::Long(i64::from(e.stand_moves())));
    }
    if kind(e) != "mannequin" {
        return None;
    }
    Some(match key {
        "profile" => Val::Text(profile_json(&e.mannequin_profile()).to_string()),
        "description" => Val::Text(
            e.mannequin_description()
                .map_or_else(String::new, |d| d.to_json().to_string()),
        ),
        "main_hand" => Val::Long(match e.meta.get(avatar::DATA_PLAYER_MAIN_HAND.index) {
            Some(MetaValue::HumanoidArm(0)) => 0,
            _ => 1,
        }),
        "skin_parts" => Val::Long(
            match e.meta.get(avatar::DATA_PLAYER_MODE_CUSTOMISATION.index) {
                Some(MetaValue::Byte(b)) => i64::from(*b) & 0x7f,
                _ => 0x7f,
            },
        ),
        _ => return None,
    })
}

/// Writes a mannequin or wither bar property, none when it has none or the value does not fit.
pub(super) fn write(e: &mut GameEntity, key: &str, v: &Val) -> Option<()> {
    if is_bar(key) {
        let b = bar_mut(e)?;
        match key {
            "bar_title" => b.name = Component::from_json_str(v.text()?),
            "bar_color" => b.color = v.int().filter(|c| (0..7).contains(c))?,
            "bar_style" => b.overlay = v.int().filter(|c| (0..5).contains(c))?,
            "bar_flags" => b.flags = (v.int()? & 7) as u8,
            "bar_progress" => {
                let p = v.double().filter(|p| (0.0..=1.0).contains(p))?;
                b.progress = p as f32;
            }
            "bar_visible" => b.visible = v.flag()?,
            "bar_add" => {
                b.players.insert(v.int()?);
            }
            "bar_remove" => {
                b.players.remove(&v.int()?);
            }
            "bar_clear" => b.players.clear(),
            _ => return None,
        }
        return Some(());
    }
    if key == "can_move" && kind(e) == "armor_stand" {
        // Paper keeps the move switch out of the save, so a reload lets the stand move again.
        return e.set_stand_moves(v.flag()?).then_some(());
    }
    if kind(e) != "mannequin" {
        return None;
    }
    match key {
        "profile" => {
            let p = profile_of(v.text()?)?;
            e.meta.set(
                mannequin::DATA_PROFILE.index,
                MetaValue::ResolvableProfile(p),
            );
        }
        "description" => {
            // An empty text hides the label, like setHideDescription.
            let t = v.text()?;
            let d = (!t.is_empty()).then(|| Component::from_json_str(t));
            e.meta.set(
                mannequin::DATA_DESCRIPTION.index,
                MetaValue::OptionalComponent(d),
            );
        }
        "main_hand" => {
            let hand = v.int().filter(|h| (0..2).contains(h))?;
            e.meta.set(
                avatar::DATA_PLAYER_MAIN_HAND.index,
                MetaValue::HumanoidArm(hand),
            );
        }
        "skin_parts" => {
            let raw = v.int()? & 0x7f;
            e.meta.set(
                avatar::DATA_PLAYER_MODE_CUSTOMISATION.index,
                MetaValue::Byte(raw as i8),
            );
        }
        _ => return None,
    }
    Some(())
}

#[cfg(test)]
#[path = "host_species_figure_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "mannequin_dragon_jvm_tests.rs"]
mod jvm_tests;

#[cfg(test)]
#[path = "stand_life_tests.rs"]
mod stand_tests;
