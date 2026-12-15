// Burn times of cooking fuel and uses of brewing fuel.

use crate::stack;
use magnetite_protocol::types::{ComponentValue, ItemStack, ResolvableFloat, ResolvableInt};
use serde_json::Value;

/// How deep one number may point to another.
const DEPTH: u8 = 8;

/// Burn ticks of fuel in a furnace kind.
pub fn fuel_ticks(s: &ItemStack, kind: u8) -> i32 {
    parts(s, "cooking_fuel", "burn_time").map_or(0, |(ticks, _)| {
        number("int", &ticks, kind != 0, DEPTH) as i32
    })
}

/// How much faster a furnace kind cooks with a fuel.
pub fn fuel_speed(s: &ItemStack, kind: u8) -> f32 {
    parts(s, "cooking_fuel", "burn_time").map_or(1.0, |(_, speed)| {
        number("float", &speed, kind != 0, DEPTH) as f32
    })
}

/// True when the stack can be fuel.
pub fn is_fuel(s: &ItemStack, kind: u8) -> bool {
    fuel_ticks(s, kind) > 0 || stack::is(s, "minecraft:bucket")
}

/// How many brews a brewing fuel gives and how much faster they go.
pub fn brewing_fuel(s: &ItemStack) -> Option<(i32, f32)> {
    let (uses, speed) = parts(s, "brewing_fuel", "uses")?;
    Some((
        number("int", &uses, false, DEPTH) as i32,
        number("float", &speed, false, DEPTH) as f32,
    ))
}

// The amount and the speed of a fuel component.
fn parts(s: &ItemStack, name: &str, amount: &str) -> Option<(Value, Value)> {
    if s.is_empty() || !stack::has(s, name) {
        return None;
    }
    if let Some(ComponentValue::Fuel(f)) = stack::component(s, name) {
        let amount = match &f.amount {
            ResolvableInt::Constant(v) => Value::from(*v),
            ResolvableInt::Reference(key) => Value::from(key.as_str()),
        };
        let speed = match &f.speed_multiplier {
            ResolvableFloat::Constant(v) => Value::from(*v),
            ResolvableFloat::Reference(key) => Value::from(key.as_str()),
        };
        return Some((amount, speed));
    }
    let f = magnetite_data::item_components::by_id(s.item, &format!("minecraft:{name}"))?;
    let speed = f.get("speed_multiplier").cloned();
    Some((f.get(amount)?.clone(), speed.unwrap_or(Value::from(1.0))))
}

// Works out a number provider of the data pack.
fn number(kind: &str, v: &Value, fast: bool, depth: u8) -> f64 {
    if let Some(n) = v.as_f64() {
        return n;
    }
    if depth == 0 {
        return 0.0;
    }
    if let Some(key) = v.as_str() {
        let path = key.trim_start_matches("minecraft:");
        let file = format!("context_{kind}_provider/{path}.json");
        return magnetite_data::files::data_json(&file)
            .map_or(0.0, |v| number(kind, &v, fast, depth - 1));
    }
    let part = |name: &str| {
        v.get(name)
            .map_or(0.0, |v| number(kind, v, fast, depth - 1))
    };
    let what = v.get("type").and_then(Value::as_str).unwrap_or_default();
    match what.trim_start_matches("minecraft:") {
        "conditional" => {
            let cooks_fast =
                v.get("condition").and_then(Value::as_str) == Some("minecraft:block/fast_cooking");
            part(if cooks_fast && fast {
                "on_true"
            } else {
                "on_false"
            })
        }
        "div" => {
            let by = part("right");
            if by == 0.0 { 0.0 } else { part("left") / by }
        }
        _ => part("value"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stack::make;
    use magnetite_protocol::types::FuelProperties;

    #[test]
    fn coal_burns_half_as_long_and_twice_as_fast_in_a_blast_furnace() {
        let coal = make("minecraft:coal", 1);
        assert_eq!((fuel_ticks(&coal, 0), fuel_ticks(&coal, 1)), (1600, 800));
        assert_eq!((fuel_speed(&coal, 0), fuel_speed(&coal, 1)), (1.0, 2.0));
        assert!(!is_fuel(&make("minecraft:nether_brick_fence", 1), 0));
    }

    #[test]
    fn a_stack_may_carry_its_own_fuel_values() {
        let mut stone = make("minecraft:stone", 1);
        assert_eq!((fuel_ticks(&stone, 0), brewing_fuel(&stone)), (0, None));
        let fuel = |amount| {
            ComponentValue::Fuel(FuelProperties {
                amount: ResolvableInt::Constant(amount),
                speed_multiplier: ResolvableFloat::Constant(4.0),
            })
        };
        stack::set_component(&mut stone, "cooking_fuel", fuel(70));
        stack::set_component(&mut stone, "brewing_fuel", fuel(3));
        assert_eq!((fuel_ticks(&stone, 1), fuel_speed(&stone, 1)), (70, 4.0));
        assert_eq!(brewing_fuel(&stone), Some((3, 4.0)));
        let powder = make("minecraft:blaze_powder", 1);
        assert_eq!(brewing_fuel(&powder), Some((20, 1.0)));
    }
}
