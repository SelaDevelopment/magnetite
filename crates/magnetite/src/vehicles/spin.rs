// The riptide spin attack hits the first living thing touched.

use crate::game::{Game, GameEntity};
use magnetite_protocol::types::{ItemStack, MetaValue};

const LIVING_FLAGS: u8 = 8;
const SPIN_BIT: i8 = 4;
const SPIN_DAMAGE: f32 = 8.0;

/// A spin in progress with the tick it ends, the trident and the hand holding it.
#[derive(Debug, Clone)]
pub(crate) struct Spin {
    until: u64,
    item: ItemStack,
    hand: u8,
}

fn set_flag(e: &mut GameEntity, on: bool) {
    let cur = match e.meta.get(LIVING_FLAGS) {
        Some(MetaValue::Byte(b)) => *b,
        _ => 0,
    };
    let next = if on { cur | SPIN_BIT } else { cur & !SPIN_BIT };
    crate::survival::set_meta(e, LIVING_FLAGS, MetaValue::Byte(next));
}

/// Starts a spin of twenty ticks with the trident and sets the living entity flag.
pub(crate) fn start_spin(e: &mut GameEntity, until: u64, item: ItemStack, hand: u8) {
    set_flag(e, true);
    if let Some(p) = e.player_mut() {
        p.actions.spin = Some(Spin { until, item, hand });
    }
}

// A full strength attack with the spinning trident on a touched entity.
fn spin_hit(game: &mut Game, id: i32, target: i32, spin: &Spin) {
    let mut fx = Vec::new();
    {
        let near = |area: &magnetite_entity::Aabb| game.ids_in(area);
        let ours = |_: i32| true;
        let reader = crate::explosion::Reader(&game.chunks);
        let arena = crate::combat::Arena {
            entities: &game.entities,
            tick: game.tick,
            blocks: &reader,
            near: &near,
            ours: &ours,
            teams: Some(&game.world.cmd.scoreboard),
            dragons: &game.dragons,
            shielded: &|who, at| game.spawn_protected(who, at),
        };
        // Safe because the commit phase runs alone and the attack never borrows the attacker twice.
        let Some(p) = (unsafe { game.entities.get_unchecked(id) }) else {
            return;
        };
        let hit = crate::combat::SpinHit {
            damage: SPIN_DAMAGE,
            weapon: spin.item.clone(),
            slot: if spin.hand == 0 {
                "mainhand"
            } else {
                "offhand"
            },
        };
        crate::combat::player_attack(&arena, p, target, Some(hit), &mut fx);
    }
    game.apply_effects(fx);
}

/// Hits what a spinning player touches and ends spins that are over.
pub(crate) fn tick(game: &mut Game) {
    let before = game.dims.active;
    let ids: Vec<i32> = game.views.keys().copied().collect();
    let now = game.tick;
    for id in ids {
        let Some(p) = game.entities.get(id) else {
            continue;
        };
        let Some(spin) = p.player().and_then(|s| s.actions.spin.clone()) else {
            continue;
        };
        let dim = p.dim;
        game.enter(dim);
        let Some(p) = game.entities.get(id) else {
            continue;
        };
        // The box the player sweeps this tick.
        let bbox = p.bbox();
        let hit_wall = p.horizontal_collision;
        let mut hit = None;
        let mut alone = true;
        if now < spin.until {
            for other in game.ids_in(&bbox) {
                if other == id {
                    continue;
                }
                let Some(s) = game.entities.published(other).map(|p| p.read()) else {
                    continue;
                };
                // Safe because the commit phase runs alone.
                let spirit = unsafe { game.entities.get_shared(other) };
                if spirit.is_some_and(crate::survival::is_spectator) {
                    continue;
                }
                alone = false;
                let living = magnetite_data::entities::by_id(s.kind).is_some_and(|k| k.is_living());
                if s.alive && living {
                    // Safe because the commit phase runs alone.
                    let refused = unsafe { game.entities.get_shared(id) }
                        .zip(unsafe { game.entities.get_shared(other) })
                        .is_some_and(|(p, t)| magnetite_entity::body_hooks::spin(p, t));
                    if refused {
                        continue;
                    }
                    hit = Some(other);
                    break;
                }
            }
        }
        if let Some(target) = hit {
            spin_hit(game, id, target, &spin);
        }
        if (hit.is_some() || now >= spin.until || alone && hit_wall)
            && let Some(p) = game.entities.get_mut(id)
        {
            set_flag(p, false);
            if let Some(s) = p.player_mut() {
                s.actions.spin = None;
            }
        }
    }
    game.enter(before);
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_entity::enchant_fx::{EnchantContext, enchanted_stack, modify_value};
    use magnetite_entity::loot::LootEntity;

    fn on(kind: &str, weapon: &ItemStack) -> f32 {
        let them = LootEntity {
            kind: format!("minecraft:{kind}"),
            living: true,
            ..Default::default()
        };
        let ctx = EnchantContext {
            this: Some(&them),
            ..Default::default()
        };
        let mut rng = magnetite_entity::Rng::new(1);
        modify_value("damage", weapon, ctx, SPIN_DAMAGE, &mut rng)
    }

    #[test]
    fn impaling_adds_damage_against_aquatic_mobs_only() {
        let t = enchanted_stack("trident", &[("impaling", 2)]);
        assert_eq!(on("cod", &t), SPIN_DAMAGE + 5.0);
        assert_eq!(on("cow", &t), SPIN_DAMAGE);
        let sharp = enchanted_stack("trident", &[("sharpness", 3)]);
        assert_eq!(on("cow", &sharp), SPIN_DAMAGE + 2.0);
    }
}
