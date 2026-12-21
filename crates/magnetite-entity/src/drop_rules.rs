// Game rules and names behind the items that broken entities leave.

use crate::entity::Entity;
use magnetite_data::entity_data::entity;
use magnetite_protocol::types::{ComponentValue, ItemStack, MetaValue, TypedComponent};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

struct Rules {
    entity_drops: AtomicBool,
    mob_griefing: AtomicBool,
    tnt_explodes: AtomicBool,
}

impl Rules {
    const fn new() -> Self {
        Self {
            entity_drops: AtomicBool::new(true),
            mob_griefing: AtomicBool::new(true),
            tnt_explodes: AtomicBool::new(true),
        }
    }
}

#[cfg(not(test))]
fn rules() -> &'static Rules {
    static RULES: Rules = Rules::new();
    &RULES
}

// Tests share one process.
#[cfg(test)]
fn rules() -> &'static Rules {
    thread_local! {
        static RULES: &'static Rules = Box::leak(Box::new(Rules::new()));
    }
    RULES.with(|r| *r)
}

/// Sets whether broken vehicles and fixtures drop their item.
pub fn set_entity_drops(on: bool) {
    rules().entity_drops.store(on, Relaxed);
}

/// Sets whether mobs may break fixtures.
pub fn set_mob_griefing(on: bool) {
    rules().mob_griefing.store(on, Relaxed);
}

/// Sets whether tnt blows up.
pub fn set_tnt_explodes(on: bool) {
    rules().tnt_explodes.store(on, Relaxed);
}

/// True when entities drop what they are made of.
pub fn entity_drops() -> bool {
    rules().entity_drops.load(Relaxed)
}

pub(crate) fn tnt_explodes() -> bool {
    rules().tnt_explodes.load(Relaxed)
}

pub(crate) fn mob_griefing() -> bool {
    rules().mob_griefing.load(Relaxed)
}

impl<P> Entity<P> {
    /// An item that carries the name of the entity.
    pub fn own_item(&self, name: &str) -> Option<ItemStack> {
        let id = magnetite_data::registries::ITEM.id(name)?;
        let mut stack = ItemStack::new(id as i32, 1);
        if let Some(MetaValue::OptionalComponent(Some(title))) =
            self.meta.get(entity::DATA_CUSTOM_NAME.index)
            && let Some(kind) =
                magnetite_data::registries::DATA_COMPONENT_TYPE.id("minecraft:custom_name")
        {
            stack.components.added.push(TypedComponent {
                kind: kind as i32,
                value: ComponentValue::Text(title.clone()),
            });
        }
        Some(stack)
    }
}
