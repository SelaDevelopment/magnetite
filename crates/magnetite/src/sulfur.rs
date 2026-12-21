// Sulfur cube clicks and fuses on the game side.

use crate::game::{Game, GameEntity};
use magnetite_block::Dir;
use magnetite_data::entity_data::sulfur_cube;
use magnetite_entity::Gone;
use magnetite_entity::entity_hooks;
use magnetite_entity::gameevent::{Emission, GameEvent};
use magnetite_entity::mob::equip::BODY;
use magnetite_entity::work_hooks::{self, Swallow};
use magnetite_entity::{Effect, GameOp, TArg, Vec3, mth};
use magnetite_protocol::types::{ItemStack, MetaValue};

fn held_in(tag: &str, held: &ItemStack) -> bool {
    !held.is_empty() && magnetite_block::items::stack::in_tag("minecraft:item", tag, held.item)
}

/// A player uses an item on a sulfur cube. None leaves it to others.
pub(crate) fn click(
    (p, hand): (&mut GameEntity, u8),
    e: &mut GameEntity,
    held: &ItemStack,
    tnt_ok: bool,
    fx: &mut Vec<Effect>,
) -> Option<bool> {
    let (selected, creative) = p
        .player()
        .map_or((0, false), |s| (s.inventory.selected, s.creative));
    let item = if held.is_empty() {
        ""
    } else {
        magnetite_entity::item_info::item_name(held.item)
    };
    let consume = |p: &mut GameEntity| {
        if !creative {
            let mut left = held.clone();
            left.count -= 1;
            crate::mobs::set_slot(p, selected, left);
        }
    };
    let baby = e.mob().is_some_and(|m| m.x.age < 0);
    if baby {
        if held_in("minecraft:sulfur_cube_food", held) && e.sulfur_feed(fx) {
            consume(p);
            return Some(true);
        }
        return None;
    }
    if e.sulfur_primed() {
        return Some(false);
    }
    if e.sulfur_can_explode() && matches!(item, "flint_and_steel" | "fire_charge") {
        if !tnt_ok {
            if let Some(sim) = p.player() {
                sim.link
                    .send(&magnetite_protocol::packets::play::SystemChat {
                        message: magnetite_text::Component::translate(
                            "block.minecraft.tnt.disabled",
                            vec![],
                        ),
                        overlay: true,
                    });
            }
            return Some(false);
        }
        fx.push(Effect::Game(GameOp::PrimeSulfur {
            cube: e.id,
            imminent: false,
            powered_only: false,
        }));
        if item == "fire_charge" {
            consume(p);
        } else if !creative {
            let mut s = held.clone();
            crate::wear::hurt(p, &mut s, 1, crate::wear::hand_slot(selected), fx);
            crate::mobs::set_slot(p, selected, s);
        }
        crate::stats::item(p, crate::stats::Kind::Used, held.item, 1);
        return Some(true);
    }
    if item == "shears" && e.sulfur_full() {
        let cut = e.equipment(BODY);
        let asked = crate::life_events::shear((p.id, hand), e, held, vec![cut.clone()]);
        let Some(drops) = asked else {
            crate::player_events::resync_hands(p);
            return Some(false);
        };
        e.sulfur_shear(drops, fx);
        crate::gameevents::emit(fx, GameEvent::Shear, e.pos.to_array(), Some(p.id));
        if !creative {
            let mut s = held.clone();
            crate::wear::hurt(p, &mut s, 1, crate::wear::hand_slot(selected), fx);
            crate::mobs::set_slot(p, selected, s);
        }
        fx.push(Effect::Trigger {
            player: p.id,
            trigger: "minecraft:player_sheared_equipment",
            args: vec![("item", TArg::Item(cut)), ("entity", TArg::Ent(e.id))],
        });
        return Some(true);
    }
    if magnetite_entity::mob::sulfur::swallowable(held) {
        if !e.sulfur_can_swallow(held) {
            return Some(false);
        }
        let mut one = held.clone();
        one.count = 1;
        let old = e.equipment(BODY);
        return Some(match work_hooks::swallow(e, p.id, &old, &one) {
            Swallow::Takes => {
                e.sulfur_swallow(held, fx);
                consume(p);
                true
            }
            Swallow::Instead(item) => {
                e.sulfur_swallow(&item, fx);
                true
            }
            Swallow::Nothing => false,
        });
    }
    if item == "bucket" && e.is_alive() {
        return bucket_pickup(p, e, held, fx);
    }
    None
}

// An empty bucket scoops up the cube. None leaves the click.
fn bucket_pickup(
    p: &mut GameEntity,
    e: &mut GameEntity,
    held: &ItemStack,
    fx: &mut Vec<Effect>,
) -> Option<bool> {
    let bucket = magnetite_entity::mob::sulfur_bucket::sulfur_cube_bucket(e)?;
    // Paper asks before the sound.
    let hand = crate::vehicles::hand_of(p);
    let asked = magnetite_entity::player_hooks::bucket_entity(p.id, e.id, held, &bucket, hand);
    let Some(bucket) = asked else {
        crate::player_events::resync_hands(p);
        return Some(false);
    };
    let seed = e.rng.next_long();
    if let Some(packet) = magnetite_entity::sound_packet(
        "minecraft:item.bucket.fill_sulfur_cube",
        magnetite_entity::NEUTRAL,
        e.pos,
        1.0,
        1.0,
        seed,
    ) {
        fx.push(Effect::Sound { pos: e.pos, packet });
    }
    // The bucket stays only in creative.
    let (selected, creative) = p
        .player()
        .map_or((0, false), |s| (s.inventory.selected, s.creative));
    let mut left = held.clone();
    if !creative {
        left.count -= 1;
    }
    if left.count <= 0 {
        crate::mobs::set_slot(p, selected, bucket.clone());
    } else {
        crate::mobs::set_slot(p, selected, left);
        crate::containers::give_or_toss(p, bucket.clone(), fx);
    }
    crate::advancements::fire(p, "minecraft:filled_bucket", || {
        vec![(
            "item",
            crate::advancements::Arg::Item(crate::advancements::ItemF::of(&bucket)),
        )]
    });
    let drop = entity_hooks::unleash(e, "LEASHED_GONE", None, true);
    e.unleash(drop.unwrap_or(true), fx);
    e.discard(Gone::Pickup, fx);
    Some(true)
}

// Strongest signal at a block or around it.
fn powered(game: &mut Game, at: [i32; 3]) -> bool {
    game.with_level(|lvl| {
        let around = magnetite_block::redstone::best_neighbor_signal(lvl, at);
        let own = Dir::ALL
            .into_iter()
            .map(|d| magnetite_block::redstone::signal(lvl, at, d))
            .max()
            .unwrap_or(0);
        around.max(own) > 0
    })
}

/// Lights the fuse of an explosive sulfur cube.
pub(crate) fn prime(game: &mut Game, id: i32, imminent: bool, powered_only: bool) {
    let Some(e) = game.ent(id) else {
        return;
    };
    if e.removed || !e.sulfur_can_explode() {
        return;
    }
    let fuse = e
        .sulfur_archetype()
        .and_then(|a| a.explosion)
        .map_or(80, |x| x.0);
    let at = [
        mth::floor(e.pos.x),
        mth::floor(e.pos.y),
        mth::floor(e.pos.z),
    ];
    if powered_only && !powered(game, at) {
        return;
    }
    if !game
        .world
        .cmd
        .rules
        .bool(magnetite_command::rules::id::TNT_EXPLODES)
    {
        return;
    }
    let mut fx = Vec::new();
    let Some(e) = game.entities.get_mut(id) else {
        return;
    };
    let fuse = if imminent {
        e.rng.next_int((fuse / 4).max(1)) + fuse / 8
    } else {
        fuse
    };
    let Some(fuse) = magnetite_entity::mob_hooks::ignite(e, fuse) else {
        return;
    };
    e.meta
        .set(sulfur_cube::MAX_FUSE.index, MetaValue::Int(fuse));
    crate::dispense_entity::save_fuse(e, fuse);
    let size = e.mob().map_or(1, |m| m.x.size);
    let pitch = (e.rng.next_float() - e.rng.next_float()) * 0.2 + 1.0;
    let seed = e.rng.next_long();
    if let Some(packet) = magnetite_entity::sound_packet(
        "minecraft:entity.tnt.primed",
        magnetite_entity::NEUTRAL,
        e.pos,
        0.4 * size as f32,
        pitch,
        seed,
    ) {
        fx.push(Effect::Sound { pos: e.pos, packet });
    }
    let at = e.pos;
    e.needs_sync = true;
    let state = e.pub_state();
    if let Some(p) = game.entities.published(id) {
        p.publish(&state);
    }
    game.queue_game_event(
        Emission::new(GameEvent::PrimeFuse, at.to_array())
            .by(Some(magnetite_entity::gameevent::Source::by_id(id))),
    );
    game.sulfur_fuses.retain(|f| f.0 != id);
    game.sulfur_fuses.push((id, fuse.max(1)));
    game.apply_effects(fx);
}

/// Explosion center, power and fire of a lit sulfur cube.
pub(crate) fn blast(e: &GameEntity) -> (Vec3, f32, bool) {
    let (power, fire) = e
        .sulfur_archetype()
        .and_then(|a| a.explosion)
        .map_or((3.0, false), |x| (x.1, x.2));
    let at = e.pos + Vec3::new(0.0, f64::from(e.size().height) * 0.0625, 0.0);
    (at, power, fire)
}

#[cfg(test)]
#[path = "sulfur_tests.rs"]
mod tests;
