// Bowls and flowers players use on mooshrooms.

use crate::game::GameEntity;
use crate::host_species::{put_tag, tag};
use crate::mobs::{consume, set_slot};
use magnetite_block::items::stack::{item_name, set_component, stack_of};
use magnetite_data::entity_data::mushroom_cow;
use magnetite_data::files;
use magnetite_data::registries::{ITEM, MOB_EFFECT};
use magnetite_entity::{Effect, Vec3};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::LevelParticles;
use magnetite_protocol::types::{
    ComponentValue, ItemStack, MetaValue, Particle, ParticleOptions, StewEffect,
};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Saved field with the effects of the next stew.
const STEW: &str = "stew_effects";
/// Variant of mooshrooms that eat flowers.
const BROWN: i32 = 1;

/// A player uses an item on a mooshroom. False when it does nothing special.
pub(crate) fn click(
    p: &mut GameEntity,
    e: &mut GameEntity,
    held: &ItemStack,
    fx: &mut Vec<Effect>,
) -> bool {
    if held.is_empty() || e.mob().is_none_or(|m| m.x.age < 0) {
        return false;
    }
    if item_name(held.item) == "minecraft:bowl" {
        fill_bowl(p, e, held, fx);
        return true;
    }
    let variant = e.meta.get(mushroom_cow::DATA_TYPE.index);
    if !matches!(variant, Some(MetaValue::Int(BROWN))) {
        return false;
    }
    let Some(effects) = flowers().get(&held.item) else {
        return false;
    };
    let mid = e.pos + Vec3::new(0.0, f64::from(e.size().height) * 0.5, 0.0);
    if tag(e, STEW).is_some() {
        puff("minecraft:smoke", ParticleOptions::None, 2, mid, fx);
        return true;
    }
    consume(p, held);
    let (color, power) = (-1, 1.0);
    let swirl = ParticleOptions::Spell { color, power };
    puff("minecraft:effect", swirl, 4, mid, fx);
    put_tag(e, STEW, Some(effects.clone()));
    e.play_sound("minecraft:entity.mooshroom.eat", 2.0, 1.0, fx);
    true
}

// Fills a bowl with stew. The flower it ate last gives the stew its effects.
fn fill_bowl(p: &mut GameEntity, e: &mut GameEntity, held: &ItemStack, fx: &mut Vec<Effect>) {
    let (stew, sound) = match tag(e, STEW).map(stew_effects) {
        Some(list) => {
            let mut stew = stack_of("minecraft:suspicious_stew", 1);
            let list = ComponentValue::StewEffects(list);
            set_component(&mut stew, "suspicious_stew_effects", list);
            put_tag(e, STEW, None);
            (stew, "minecraft:entity.mooshroom.suspicious_milk")
        }
        None => {
            let stew = stack_of("minecraft:mushroom_stew", 1);
            (stew, "minecraft:entity.mooshroom.milk")
        }
    };
    let Some((slot, creative)) = p.player().map(|s| (s.inventory.selected, s.creative)) else {
        return;
    };
    // A creative player keeps the bowl and gets the stew as well.
    if held.count == 1 && !creative {
        set_slot(p, slot, stew);
    } else {
        consume(p, held);
        crate::containers::give_or_toss(p, stew, fx);
    }
    e.play_sound(sound, 1.0, 1.0, fx);
}

fn stew_effects(saved: &Tag) -> Vec<StewEffect> {
    let Tag::List(list) = saved else {
        return Vec::new();
    };
    let one = |t: &Tag| {
        let c = t.as_compound()?;
        let effect = MOB_EFFECT.id(c.get("id")?.as_str()?)? as i32;
        let duration = c.get("duration").and_then(Tag::as_i64);
        let duration = duration.unwrap_or(160) as i32;
        Some(StewEffect { effect, duration })
    };
    list.iter().filter_map(one).collect()
}

// The saved effects each flower gives. The stew recipes list them.
fn flowers() -> &'static HashMap<i32, Tag> {
    static FLOWERS: OnceLock<HashMap<i32, Tag>> = OnceLock::new();
    FLOWERS.get_or_init(|| {
        let recipes = files::list("recipe/suspicious_stew_from_");
        recipes.iter().filter_map(|path| flower(path)).collect()
    })
}

fn flower(path: &str) -> Option<(i32, Tag)> {
    let recipe = files::vanilla_data(path)?;
    let recipe: serde_json::Value = serde_json::from_slice(&recipe).ok()?;
    let names = recipe["ingredients"].as_array()?;
    let mut names = names.iter().filter_map(|i| i.as_str());
    let item = names.find(|i| !i.starts_with('#') && *i != "minecraft:bowl")?;
    let effects = recipe["result"]["components"]["minecraft:suspicious_stew_effects"].as_array()?;
    let one = |e: &serde_json::Value| {
        let mut c = Compound::new();
        c.insert("id".into(), Tag::from(e["id"].as_str()?));
        let duration = e["duration"].as_i64().unwrap_or(160) as i32;
        c.insert("duration".into(), Tag::Int(duration));
        Some(Tag::Compound(c))
    };
    let effects = effects.iter().filter_map(one).collect();
    Some((ITEM.id(item)? as i32, Tag::List(effects)))
}

fn puff(name: &str, options: ParticleOptions, count: i32, at: Vec3, fx: &mut Vec<Effect>) {
    let packet = LevelParticles {
        particle: Particle::named(name, options),
        override_limiter: false,
        always_show: false,
        x: at.x,
        y: at.y,
        z: at.z,
        x_dist: 0.5,
        y_dist: 0.0,
        z_dist: 0.5,
        x_max_speed: 0.0,
        y_max_speed: 0.2,
        z_max_speed: 0.0,
        count,
        randomization: 2,
    };
    fx.push(Effect::Sound {
        pos: at,
        packet: Arc::new(packet.to_bytes()),
    });
}

#[cfg(test)]
#[path = "stews_tests.rs"]
mod tests;
