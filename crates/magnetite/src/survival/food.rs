// Hunger, exhaustion and natural regeneration.

use super::{damage, rules, state};
use crate::deeds::Tired;
use crate::game::GameEntity;
use magnetite_entity::entity_events::regain;
use magnetite_entity::{DamageSource, Effect, mth};

/// Adds exhaustion unless the player cannot be hurt.
pub(crate) fn add_exhaustion(e: &mut GameEntity, amount: f32, why: Tired) {
    if super::is_invulnerable_mode(e) || amount < 0.0 {
        return;
    }
    let amount = crate::deeds::exhaustion(e.id, amount, why);
    if let Some(st) = state(e) {
        st.exhaustion = (st.exhaustion + amount).min(40.0);
    }
}

/// Eats food points with a saturation modifier.
pub(crate) fn eat(e: &mut GameEntity, food: i32, modifier: f32) {
    let saturation = food as f32 * modifier * 2.0;
    add(e, food, saturation);
}

/// Adds food and saturation with the vanilla clamps.
pub(crate) fn add(e: &mut GameEntity, food: i32, saturation: f32) {
    let id = e.id;
    if let Some(st) = state(e) {
        let Some(level) = crate::plugin_events::food_level(id, (st.food + food).clamp(0, 20))
        else {
            return;
        };
        st.food = level;
        st.saturation = mth::clamp(st.saturation + saturation, 0.0, st.food as f32);
    }
}

// Health and food come back by themselves on peaceful.
fn peaceful(e: &mut GameEntity) {
    let age = e.age;
    if rules::difficulty() != 0 || !rules::natural_regen() {
        return;
    }
    if age.is_multiple_of(20) {
        if state(e).is_some_and(|st| st.health < st.max_health()) {
            damage::heal(e, 1.0, regain::REGEN, false);
        }
        if let Some(st) = state(e).filter(|st| st.saturation < 20.0) {
            st.saturation += 1.0;
        }
    }
    if age.is_multiple_of(10)
        && let Some(st) = state(e).filter(|st| st.food < 20)
    {
        st.food += 1;
    }
}

/// Food tick, exhaustion into hunger, regeneration and starvation.
pub(crate) fn tick(e: &mut GameEntity, tick: u64, fx: &mut Vec<Effect>) {
    peaceful(e);
    let difficulty = rules::difficulty();
    let natural = rules::natural_regen();
    let id = e.id;
    // UnsaturatedRegenRate and starvationRate.
    let [saturated, unsaturated, starve] = crate::plugin_player::regen_rates(e);
    let Some(st) = state(e) else {
        return;
    };
    if st.exhaustion > 4.0 {
        st.exhaustion -= 4.0;
        if st.saturation > 0.0 {
            st.saturation = (st.saturation - 1.0).max(0.0);
        } else if difficulty != 0
            && let Some(level) = crate::plugin_events::food_level(id, (st.food - 1).max(0))
        {
            st.food = level;
        }
    }
    let hurt = st.health < st.max_health();
    if natural && st.saturation > 0.0 && hurt && st.food >= 20 {
        st.food_timer += 1;
        if st.food_timer >= saturated {
            let spent = st.saturation.min(6.0);
            st.food_timer = 0;
            damage::heal(e, spent / 6.0, regain::SATIATED, true);
            add_exhaustion(e, spent, Tired::Regen);
        }
    } else if natural && st.food >= 18 && hurt {
        st.food_timer += 1;
        if st.food_timer >= unsaturated {
            st.food_timer = 0;
            damage::heal(e, 1.0, regain::SATIATED, false);
            add_exhaustion(e, 6.0, Tired::Regen);
        }
    } else if st.food <= 0 {
        st.food_timer += 1;
        if st.food_timer >= starve {
            st.food_timer = 0;
            let h = st.health;
            if h > 10.0 || difficulty == 3 || (h > 1.0 && difficulty == 2) {
                damage::hurt_simple(e, &DamageSource::named("starve"), 1.0, tick, fx);
            }
        }
    } else {
        st.food_timer = 0;
    }
}

#[cfg(test)]
#[path = "food_tests.rs"]
mod tests;
