// Item stack helpers, components, durability, enchantments and tags.

use magnetite_data::registries::{DATA_COMPONENT_TYPE, ITEM};
use magnetite_protocol::types::{ComponentValue, HolderIdSet, ItemStack, Tool as ToolComponent};
use serde_json::Value;
use std::sync::{Arc, OnceLock};

/// Registry name of an item id.
pub fn item_name(item: i32) -> &'static str {
    u32::try_from(item)
        .ok()
        .and_then(|i| ITEM.name(i))
        .unwrap_or("minecraft:air")
}

/// Item id by name.
pub fn item_id(name: &str) -> i32 {
    ITEM.id(name).unwrap_or(0) as i32
}

/// Stack of one named item.
pub fn stack_of(name: &str, count: i32) -> ItemStack {
    ItemStack::new(item_id(name), count)
}

/// Name with the minecraft namespace.
pub fn normalize(s: &str) -> String {
    if s.contains(':') {
        s.to_owned()
    } else {
        format!("minecraft:{s}")
    }
}

/// True when the stack is the named item.
pub fn is_item(stack: &ItemStack, name: &str) -> bool {
    !stack.is_empty() && item_name(stack.item) == normalize(name)
}

/// Registry id of a data component type.
pub fn component_id(name: &str) -> i32 {
    DATA_COMPONENT_TYPE.id(name).map_or(-1, |i| i as i32)
}

/// Value of a component the stack overrides.
pub fn patched<'a>(stack: &'a ItemStack, name: &str) -> Option<&'a ComponentValue> {
    let id = component_id(name);
    stack
        .components
        .added
        .iter()
        .find(|c| c.kind == id)
        .map(|c| &c.value)
}

/// True when the stack removed a default component.
pub fn removed(stack: &ItemStack, name: &str) -> bool {
    stack.components.removed.contains(&component_id(name))
}

/// Default component of the stack's item in vanilla JSON form.
pub fn default_component(stack: &ItemStack, name: &str) -> Option<&'static Value> {
    magnetite_data::item_components::by_id(stack.item, name)
}

/// The entry a component names in the registry of the same name.
pub fn entry_of(stack: &ItemStack, name: &str) -> Option<String> {
    match patched(stack, name) {
        Some(ComponentValue::VarInt(n)) => {
            let known = magnetite_data::network::registry(name)?;
            let entry = known.entries.get(usize::try_from(*n).ok()?)?;
            Some(entry.id.clone())
        }
        Some(_) => None,
        None if removed(stack, name) => None,
        None => default_component(stack, name)?.as_str().map(str::to_owned),
    }
}

/// True when the stack has the component by override or default.
pub fn has_component(stack: &ItemStack, name: &str) -> bool {
    patched(stack, name).is_some()
        || (!removed(stack, name) && default_component(stack, name).is_some())
}

/// Replaces or adds a component override.
pub fn set_component(stack: &mut ItemStack, name: &str, value: ComponentValue) {
    let id = component_id(name);
    if id < 0 {
        return;
    }
    magnetite_entity::put_component(stack, id, value);
}

/// Current damage of a stack.
pub fn damage(stack: &ItemStack) -> i32 {
    match patched(stack, "minecraft:damage") {
        Some(ComponentValue::VarInt(d)) => *d,
        _ => default_component(stack, "minecraft:damage")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32,
    }
}

/// Sets the damage of a stack.
pub fn set_damage(stack: &mut ItemStack, damage: i32) {
    set_component(
        stack,
        "minecraft:damage",
        ComponentValue::VarInt(damage.max(0)),
    );
}

/// Max damage of a stack.
pub fn max_damage(stack: &ItemStack) -> i32 {
    if removed(stack, "minecraft:max_damage") {
        return 0;
    }
    match patched(stack, "minecraft:max_damage") {
        Some(ComponentValue::VarInt(d)) => *d,
        _ => magnetite_data::item_components::max_damage(stack.item),
    }
}

/// True when the stack takes durability damage.
pub fn is_damageable(stack: &ItemStack) -> bool {
    !stack.is_empty() && max_damage(stack) > 0 && !has_component(stack, "minecraft:unbreakable")
}

/// Level of a named enchantment on the stack.
pub fn enchant_level(stack: &ItemStack, enchantment: &str) -> i32 {
    let Some(reg) = magnetite_data::network::registry("minecraft:enchantment") else {
        return 0;
    };
    let Some(id) = reg.id_of(&normalize(enchantment)) else {
        return 0;
    };
    match patched(stack, "minecraft:enchantments") {
        Some(ComponentValue::Enchantments(list)) => list
            .iter()
            .find(|e| e.enchantment == id as i32)
            .map_or(0, |e| e.level),
        _ => 0,
    }
}

/// Takes durability damage with Unbreaking.
pub fn hurt(stack: &mut ItemStack, amount: i32, rand: &mut dyn FnMut(i32) -> i32) -> bool {
    if !is_damageable(stack) || amount <= 0 {
        return false;
    }
    let unbreaking = enchant_level(stack, "minecraft:unbreaking");
    let mut taken = 0;
    for _ in 0..amount {
        if unbreaking > 0 && rand(unbreaking + 1) != 0 {
            continue;
        }
        taken += 1;
    }
    if taken == 0 {
        return false;
    }
    let new = damage(stack) + taken;
    if new >= max_damage(stack) {
        stack.count = 0;
        return true;
    }
    set_damage(stack, new);
    false
}

/// Tag membership of a registry id.
pub fn in_tag(registry: &str, tag: &str, id: i32) -> bool {
    let tag = normalize(tag.trim_start_matches('#'));
    magnetite_data::network::tags()
        .get(registry)
        .and_then(|t| t.get(&tag))
        .is_some_and(|ids| ids.contains(&id))
}

/// True when a block id is in a block tag.
pub fn block_in_tag(tag: &str, block: u32) -> bool {
    in_tag("minecraft:block", tag, block as i32)
}

/// True when an item id is in an item tag.
pub fn item_in_tag(tag: &str, item: i32) -> bool {
    in_tag("minecraft:item", tag, item)
}

/// True when a block id matches JSON.
pub fn json_matches_block(v: &Value, block: u32) -> bool {
    match v {
        Value::String(s) => match s.strip_prefix('#') {
            Some(tag) => block_in_tag(tag, block),
            None => block_name(block) == normalize(s),
        },
        Value::Array(a) => a.iter().any(|x| json_matches_block(x, block)),
        _ => false,
    }
}

/// True when an item id matches JSON.
pub fn json_matches_item(v: &Value, item: i32) -> bool {
    match v {
        Value::String(s) => match s.strip_prefix('#') {
            Some(tag) => item_in_tag(tag, item),
            None => item_name(item) == normalize(s),
        },
        Value::Array(a) => a.iter().any(|x| json_matches_item(x, item)),
        _ => false,
    }
}

/// One rule of a tool.
#[derive(Debug, Clone)]
pub struct ToolRule {
    /// Blocks the rule matches.
    pub blocks: BlockSet,
    /// Speed override.
    pub speed: Option<f32>,
    /// Correct tool for drops override.
    pub correct: Option<bool>,
}

/// Blocks as a tag or an id list.
#[derive(Debug, Clone)]
pub enum BlockSet {
    /// A block tag.
    Tag(String),
    /// Block ids.
    Ids(Vec<u32>),
}

impl BlockSet {
    /// True when the block is in the set.
    pub fn has(&self, block: u32) -> bool {
        match self {
            BlockSet::Tag(t) => block_in_tag(t, block),
            BlockSet::Ids(ids) => ids.contains(&block),
        }
    }
}

/// The tool component of a stack.
#[derive(Debug, Clone)]
pub struct ToolData {
    /// The first matching speed and drop rules win.
    pub rules: Vec<ToolRule>,
    /// Speed when no rule sets one.
    pub default_speed: f32,
    /// Durability per mined block.
    pub damage_per_block: i32,
    /// Breaks blocks in creative.
    pub creative_destroy: bool,
}

impl ToolData {
    /// Mining speed on a block.
    pub fn speed(&self, block: u32) -> f32 {
        self.rules
            .iter()
            .find(|r| r.speed.is_some() && r.blocks.has(block))
            .and_then(|r| r.speed)
            .unwrap_or(self.default_speed)
    }

    /// True when the tool gets drops from a block.
    pub fn correct_for_drops(&self, block: u32) -> bool {
        self.rules
            .iter()
            .find(|r| r.correct.is_some() && r.blocks.has(block))
            .and_then(|r| r.correct)
            .unwrap_or(false)
    }
}

fn set_from_json(v: &Value) -> BlockSet {
    match v {
        Value::String(s) => match s.strip_prefix('#') {
            Some(t) => BlockSet::Tag(t.to_owned()),
            None => BlockSet::Ids(vec![crate::state::block_id_of(s)]),
        },
        Value::Array(a) => BlockSet::Ids(
            a.iter()
                .filter_map(Value::as_str)
                .map(crate::state::block_id_of)
                .collect(),
        ),
        _ => BlockSet::Ids(Vec::new()),
    }
}

fn tool_from_json(v: &Value) -> ToolData {
    ToolData {
        rules: v["rules"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|r| ToolRule {
                        blocks: set_from_json(&r["blocks"]),
                        speed: r["speed"].as_f64().map(|f| f as f32),
                        correct: r["correct_for_drops"].as_bool(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        default_speed: v["default_mining_speed"].as_f64().unwrap_or(1.0) as f32,
        damage_per_block: v["damage_per_block"].as_i64().unwrap_or(1) as i32,
        creative_destroy: v["can_destroy_blocks_in_creative"]
            .as_bool()
            .unwrap_or(true),
    }
}

fn tool_from_wire(t: &ToolComponent) -> ToolData {
    ToolData {
        rules: t
            .rules
            .iter()
            .map(|r| ToolRule {
                blocks: match &r.blocks {
                    HolderIdSet::Tag(s) => BlockSet::Tag(s.clone()),
                    HolderIdSet::Ids(ids) => BlockSet::Ids(ids.iter().map(|&i| i as u32).collect()),
                },
                speed: r.speed,
                correct: r.correct_for_drops,
            })
            .collect(),
        default_speed: t.default_mining_speed,
        damage_per_block: t.damage_per_block,
        creative_destroy: t.can_destroy_blocks_in_creative,
    }
}

/// Tool component of a stack.
pub fn tool(stack: &ItemStack) -> Option<Arc<ToolData>> {
    if stack.is_empty() || removed(stack, "minecraft:tool") {
        return None;
    }
    if let Some(ComponentValue::Tool(t)) = patched(stack, "minecraft:tool") {
        return Some(Arc::new(tool_from_wire(t)));
    }
    static TABLE: OnceLock<Vec<Option<Arc<ToolData>>>> = OnceLock::new();
    let t = TABLE.get_or_init(|| {
        (0..ITEM.names.len() as i32)
            .map(|i| {
                magnetite_data::item_components::by_id(i, "minecraft:tool")
                    .map(|v| Arc::new(tool_from_json(v)))
            })
            .collect()
    });
    t.get(usize::try_from(stack.item).ok()?)?.clone()
}

/// Registry name of a block id.
pub fn block_name(block: u32) -> &'static str {
    magnetite_data::registries::BLOCK
        .name(block)
        .unwrap_or("minecraft:air")
}

/// True when an enchantment of a stack is in an enchantment tag.
pub fn has_enchant_tag(stack: &ItemStack, tag: &str) -> bool {
    let Some(reg) = magnetite_data::network::registry("minecraft:enchantment") else {
        return false;
    };
    magnetite_entity::item_info::enchantments(stack)
        .iter()
        .filter_map(|(name, _)| reg.id_of(&format!("minecraft:{name}")))
        .any(|id| in_tag("minecraft:enchantment", tag, id as i32))
}
