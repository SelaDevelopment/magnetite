// Clicks on wolves, cats, parrots and ocelots.

use crate::advancements::{Arg, EntF};
use crate::combat::hurt_victim;
use crate::feeding::{feed, use_food};
use crate::game::GameEntity;
use crate::mobs::{consume, item_name, tame_cancelled};
use magnetite_block::items::stack::{in_tag, item_in_tag};
use magnetite_data::entity_data::{cat, wolf};
use magnetite_entity::entity_events::{EffectCause, cause};
use magnetite_entity::{
    DamageSource, Effect, EffectSpec, Store, entity_hooks, item_info, sound_packet,
};
use magnetite_protocol::types::{ItemStack, MetaValue};

/// Sound category of players.
const PLAYERS: i32 = 7;
/// Ticks a cookie poisons a parrot.
const COOKIE_POISON: i32 = 900;

/// A click of a player on a pet.
pub(crate) struct Click<'a> {
    /// The item in the hand.
    pub held: &'a ItemStack,
    /// True for the owner of the pet.
    pub mine: bool,
    /// True once someone tamed it.
    pub tame: bool,
    /// True while it is angry.
    pub angry: bool,
    pub creative: bool,
    pub entities: &'a Store<GameEntity>,
    pub tick: u64,
}

// Where a pet keeps the color of its collar.
fn collar_slot(kind: &str) -> Option<u8> {
    match kind {
        "wolf" => Some(wolf::DATA_COLLAR_COLOR.index),
        "cat" => Some(cat::DATA_COLLAR_COLOR.index),
        _ => None,
    }
}

// Collars start out red.
fn collar_color(e: &GameEntity, slot: u8) -> u8 {
    match e.meta.get(slot) {
        Some(MetaValue::Int(c)) => *c as u8,
        _ => 14,
    }
}

/// A dye on fur or a collar. Only the cat tells the player as well.
pub(crate) fn dye_sound(e: &mut GameEntity, player: Option<i32>, fx: &mut Vec<Effect>) {
    let seed = e.rng.next_long();
    let sound = sound_packet("minecraft:item.dye.use", PLAYERS, e.pos, 1.0, 1.0, seed);
    let Some(packet) = sound else { return };
    let pos = e.pos;
    fx.push(match player {
        Some(player) => Effect::SoundExcept {
            pos,
            packet,
            player,
        },
        None => Effect::Sound { pos, packet },
    });
}

/// The pet a player clicked. None when it is none of them.
pub(crate) fn click(
    p: &mut GameEntity,
    e: &mut GameEntity,
    c: &Click<'_>,
    fx: &mut Vec<Effect>,
) -> Option<bool> {
    Some(match e.mob()?.x.name {
        "wolf" => dog(p, e, c, fx),
        "cat" => house_cat(p, e, c, fx),
        "parrot" => parrot(p, e, c, fx),
        "ocelot" => ocelot(p, e, c, fx),
        _ => return None,
    })
}

fn stays(e: &mut GameEntity) {
    if let Some(m) = e.mob_mut() {
        m.x.persistent = true;
    }
}

// One try in some tames the pet.
fn try_tame(p: &mut GameEntity, e: &mut GameEntity, tries: i32, fx: &mut Vec<Effect>) {
    if e.rng.next_int(tries) != 0 || tame_cancelled(e, p.id) {
        e.broadcast_status(6, fx);
        return;
    }
    if e.tame(p.id) {
        e.set_owner_uuid(p.uuid);
    }
    crate::advancements::fire(p, "minecraft:tame_animal", || {
        vec![("entity", Arg::Entity(EntF::of(e)))]
    });
    match e.mob().map_or("", |m| m.x.name) {
        "wolf" => {
            e.stay_put();
            e.forget_target();
            e.order_sit(true);
        }
        "cat" => e.order_sit(true),
        _ => {}
    }
    e.broadcast_status(7, fx);
}

// Food heals a hurt pet by a multiple of its nutrition.
fn heal(p: &mut GameEntity, e: &mut GameEntity, c: &Click<'_>, by: f32, fx: &mut Vec<Effect>) {
    let food = magnetite_entity::item_info::food(c.held);
    let health = food.map_or(by, |f| by * f.nutrition as f32);
    use_food(p, e, c.held, fx);
    e.heal_by_food(health);
    e.eating_sound(fx);
}

// Dyes the collar. None when the dye changes nothing.
fn dye_collar(p: &mut GameEntity, e: &mut GameEntity, c: &Click<'_>) -> Option<bool> {
    let name = e.mob()?.x.name;
    let slot = collar_slot(name)?;
    if !item_in_tag(&format!("minecraft:{name}_collar_dyes"), c.held.item) {
        return None;
    }
    let color = item_info::dye(c.held).filter(|d| *d != collar_color(e, slot))?;
    let Some(color) = entity_hooks::dye(e, p.id, color) else {
        crate::player_events::resync_hands(p);
        return Some(false);
    };
    e.meta.set(slot, MetaValue::Int(i32::from(color)));
    consume(p, c.held);
    Some(true)
}

fn dog(p: &mut GameEntity, e: &mut GameEntity, c: &Click<'_>, fx: &mut Vec<Effect>) -> bool {
    let item = item_name(c.held.item);
    if !c.tame {
        if item == "bone" && !c.angry {
            consume(p, c.held);
            try_tame(p, e, 3, fx);
            return true;
        }
        return feed(p, e, c.held, false, fx);
    }
    if e.eats(c.held) && e.can_heal() {
        heal(p, e, c, 2.0, fx);
        return true;
    }
    if c.mine
        && let Some(dyed) = dye_collar(p, e, c)
    {
        if dyed {
            dye_sound(e, Some(p.id), fx);
        }
        return dyed;
    }
    if feed(p, e, c.held, false, fx) {
        return true;
    }
    if c.mine {
        e.toggle_sit();
        e.stay_put();
        e.forget_target();
    }
    c.mine
}

fn house_cat(p: &mut GameEntity, e: &mut GameEntity, c: &Click<'_>, fx: &mut Vec<Effect>) -> bool {
    let food = e.eats(c.held);
    if !c.tame && food {
        use_food(p, e, c.held, fx);
        try_tame(p, e, 3, fx);
        stays(e);
        e.eating_sound(fx);
        return true;
    }
    if c.mine {
        if let Some(dyed) = dye_collar(p, e, c) {
            if dyed {
                dye_sound(e, None, fx);
                stays(e);
            }
            return dyed;
        }
        if food && e.can_heal() {
            heal(p, e, c, 1.0, fx);
            return true;
        }
    }
    if feed(p, e, c.held, false, fx) {
        if !c.mine {
            stays(e);
        }
        return true;
    }
    if c.mine {
        e.toggle_sit();
    }
    c.mine
}

fn parrot(p: &mut GameEntity, e: &mut GameEntity, c: &Click<'_>, fx: &mut Vec<Effect>) -> bool {
    let tagged = |tag: &str| !c.held.is_empty() && in_tag("minecraft:item", tag, c.held.item);
    if !c.tame && tagged("minecraft:parrot_food") {
        consume(p, c.held);
        e.bite_sound("minecraft:entity.parrot.eat", fx);
        try_tame(p, e, 10, fx);
        return true;
    }
    if !tagged("minecraft:parrot_poisonous_food") {
        // A parrot in the air does not listen.
        if e.on_ground && c.mine {
            e.toggle_sit();
        }
        return e.on_ground && c.mine;
    }
    consume(p, c.held);
    if let Some(poison) = EffectSpec::named("poison", 0, COOKIE_POISON) {
        e.add_mob_effect_by(poison, EffectCause::of(cause::FOOD));
    }
    if c.creative || e.mob().is_some_and(|m| !m.invulnerable) {
        let src = DamageSource {
            creative: c.creative,
            ..DamageSource::player_attack(p.id, p.pos)
        };
        let me = crate::combat::loot_of(p);
        hurt_victim((c.entities, c.tick), (p, &me), e, src, f32::MAX, fx);
    }
    true
}

fn ocelot(p: &mut GameEntity, e: &mut GameEntity, c: &Click<'_>, fx: &mut Vec<Effect>) -> bool {
    let near = p.pos.distance_sqr(e.pos) < 9.0;
    let food = e.eats(c.held);
    if !food || !near || e.trusts_players() || !e.follows_food() {
        return feed(p, e, c.held, false, fx);
    }
    use_food(p, e, c.held, fx);
    if e.rng.next_int(3) == 0 && !tame_cancelled(e, p.id) {
        e.set_trusting(true);
        e.broadcast_status(41, fx);
    } else {
        e.broadcast_status(40, fx);
    }
    true
}
