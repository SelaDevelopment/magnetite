// Entity attributes with modifiers.

use magnetite_data::registries::ATTRIBUTE;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{
    AttributeModifierEntry, AttributeSnapshot, ModifierOperation, UpdateAttributes,
};
use std::sync::Arc;

/// An encoded packet many clients share.
pub type Bytes = Arc<Vec<u8>>;

/// Modifier operations in vanilla order.
pub const ADD_VALUE: u8 = 0;
/// Adds a share of the base value.
pub const ADD_MULTIPLIED_BASE: u8 = 1;
/// Multiplies the running total.
pub const ADD_MULTIPLIED_TOTAL: u8 = 2;

/// One attribute modifier.
#[derive(Debug, Clone, PartialEq)]
pub struct Modifier {
    /// Modifier id such as minecraft:effect.speed.
    pub id: String,
    pub amount: f64,
    /// Operation.
    pub op: u8,
}

impl Modifier {
    /// The modifier.
    pub fn to_nbt(&self) -> Compound {
        let op = match self.op {
            ADD_VALUE => "add_value",
            ADD_MULTIPLIED_BASE => "add_multiplied_base",
            _ => "add_multiplied_total",
        };
        let mut c = Compound::new();
        c.insert("id".into(), Tag::String(self.id.clone()));
        c.insert("amount".into(), Tag::Double(self.amount));
        c.insert("operation".into(), Tag::String(op.into()));
        c
    }

    /// Reads a saved modifier.
    pub fn from_nbt(c: &Compound) -> Option<Modifier> {
        let amount = match c.get("amount")? {
            Tag::Double(v) => *v,
            Tag::Float(v) => f64::from(*v),
            _ => return None,
        };
        let op = match c.get("operation")?.as_str()? {
            "add_value" => ADD_VALUE,
            "add_multiplied_base" => ADD_MULTIPLIED_BASE,
            "add_multiplied_total" => ADD_MULTIPLIED_TOTAL,
            _ => return None,
        };
        Some(Modifier {
            id: c.get("id")?.as_str()?.to_owned(),
            amount,
            op,
        })
    }
}

/// One attribute with its base value and modifiers.
#[derive(Debug, Clone, PartialEq)]
pub struct Attribute {
    /// Attribute name without the namespace.
    pub name: &'static str,
    /// Base value.
    pub base: f64,
    pub modifiers: Vec<Modifier>,
}

/// Value range of an attribute.
fn range(name: &str) -> (f64, f64) {
    match name {
        "max_health" => (1.0, 1024.0),
        "armor" => (0.0, 30.0),
        "armor_toughness" | "submerged_mining_speed" => (0.0, 20.0),
        "attack_damage" | "max_absorption" | "air_drag_modifier" | "follow_range"
        | "friction_modifier" | "tempt_range" => (0.0, 2048.0),
        "attack_knockback" => (0.0, 5.0),
        "knockback_resistance" => (-2.0, 1.0),
        "luck" | "safe_fall_distance" => (-1024.0, 1024.0),
        "fall_damage_multiplier" => (0.0, 100.0),
        "gravity" => (-1.0, 1.0),
        "jump_strength" | "camera_distance" => (0.0, 32.0),
        "step_height" => (0.0, 10.0),
        "scale" => (0.0625, 16.0),
        "block_interaction_range" | "entity_interaction_range" => (0.0, 64.0),
        "below_name_distance" | "name_tag_distance" => (0.0, 512.0),
        "waypoint_transmit_range" | "waypoint_receive_range" => (0.0, 6.0e7),
        "bounciness"
        | "explosion_knockback_resistance"
        | "movement_efficiency"
        | "sneaking_speed"
        | "spawn_reinforcements"
        | "sweeping_damage_ratio"
        | "water_movement_efficiency" => (0.0, 1.0),
        _ => (0.0, 1024.0),
    }
}

// True for an attribute that clients hear of.
fn synced(name: &str) -> bool {
    !matches!(
        name,
        "attack_damage"
            | "attack_knockback"
            | "follow_range"
            | "knockback_resistance"
            | "spawn_reinforcements"
            | "tempt_range"
            | "waypoint_transmit_range"
            | "waypoint_receive_range"
    )
}

/// Registry id of an attribute name with or without namespace.
pub fn attribute_id(name: &str) -> Option<i32> {
    ATTRIBUTE.id(name).map(|i| i as i32)
}

/// Attribute list of one entity.
#[derive(Debug, Clone, Default)]
pub struct Attributes {
    list: Vec<Attribute>,
    /// Changes the own client has not heard of.
    dirty: Vec<&'static str>,
    /// Changes the watching clients have not heard of.
    unseen: Vec<&'static str>,
    /// Packet for a client that starts to watch.
    shown: Option<Arc<Vec<u8>>>,
    /// Attribute and modifier id of each modifier the save keeps.
    permanent: Vec<(&'static str, String)>,
}

const PLAYER: &[(&str, f64)] = &[
    ("max_health", 20.0),
    ("knockback_resistance", 0.0),
    ("movement_speed", 0.1_f32 as f64),
    ("armor", 0.0),
    ("armor_toughness", 0.0),
    ("max_absorption", 0.0),
    ("step_height", 0.6),
    ("scale", 1.0),
    ("gravity", 0.08),
    ("jump_strength", 0.42_f32 as f64),
    ("safe_fall_distance", 3.0),
    ("fall_damage_multiplier", 1.0),
    ("burning_time", 1.0),
    ("explosion_knockback_resistance", 0.0),
    ("water_movement_efficiency", 0.0),
    ("movement_efficiency", 0.0),
    ("oxygen_bonus", 0.0),
    ("attack_damage", 1.0),
    ("attack_speed", 4.0),
    ("luck", 0.0),
    ("block_break_speed", 1.0),
    ("mining_efficiency", 0.0),
    ("sneaking_speed", 0.3),
    ("submerged_mining_speed", 0.2),
    ("sweeping_damage_ratio", 0.0),
    ("block_interaction_range", 4.5),
    ("entity_interaction_range", 3.0),
    ("camera_distance", 4.0),
    ("waypoint_transmit_range", 6.0e7),
    ("waypoint_receive_range", 6.0e7),
    ("attack_knockback", 0.0),
    ("bounciness", 0.0),
    ("air_drag_modifier", 1.0),
    ("friction_modifier", 1.0),
    ("name_tag_distance", 64.0),
    ("below_name_distance", 10.0),
];

/// Base value a fresh player has of an attribute.
pub fn player_default(name: &str) -> Option<f64> {
    PLAYER.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

fn interned(name: &str) -> Option<&'static str> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    ATTRIBUTE
        .names
        .iter()
        .find_map(|n| n.strip_prefix("minecraft:").filter(|n| *n == name))
}

impl Attributes {
    /// Default attributes of a player.
    pub fn player() -> Self {
        Self {
            list: PLAYER
                .iter()
                .filter_map(|&(n, base)| {
                    Some(Attribute {
                        name: interned(n)?,
                        base,
                        modifiers: Vec::new(),
                    })
                })
                .collect(),
            ..Self::default()
        }
    }

    /// Attributes with these default bases.
    pub fn of_defaults(defaults: &[(&str, f64)]) -> Self {
        Self {
            list: defaults
                .iter()
                .filter_map(|&(n, base)| {
                    Some(Attribute {
                        name: interned(n)?,
                        base,
                        modifiers: Vec::new(),
                    })
                })
                .collect(),
            ..Self::default()
        }
    }

    /// All attributes.
    pub fn all(&self) -> &[Attribute] {
        &self.list
    }

    fn find(&self, name: &str) -> Option<&Attribute> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.list.iter().find(|a| a.name == name)
    }

    fn find_mut(&mut self, name: &str) -> Option<&mut Attribute> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.list.iter_mut().find(|a| a.name == name)
    }

    /// True when the attribute exists.
    pub fn has(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    /// Base value.
    pub fn base(&self, name: &str) -> f64 {
        self.find(name).map_or(0.0, |a| a.base)
    }

    /// Final value with modifiers.
    pub fn value(&self, name: &str) -> f64 {
        let Some(a) = self.find(name) else {
            return 0.0;
        };
        let mut base = a.base;
        for m in a.modifiers.iter().filter(|m| m.op == ADD_VALUE) {
            base += m.amount;
        }
        let mut total = base;
        for m in a.modifiers.iter().filter(|m| m.op == ADD_MULTIPLIED_BASE) {
            total += base * m.amount;
        }
        for m in a.modifiers.iter().filter(|m| m.op == ADD_MULTIPLIED_TOTAL) {
            total *= 1.0 + m.amount;
        }
        let (lo, hi) = range(a.name);
        if total.is_nan() {
            return lo;
        }
        total.clamp(lo, hi)
    }

    fn mark(&mut self, name: &'static str) {
        if !synced(name) {
            return;
        }
        for list in [&mut self.dirty, &mut self.unseen] {
            if !list.contains(&name) {
                list.push(name);
            }
        }
    }

    /// Sets the base value.
    pub fn set_base(&mut self, name: &str, value: f64) -> bool {
        let Some(a) = self.find_mut(name) else {
            return false;
        };
        if a.base == value {
            return true;
        }
        a.base = value;
        let n = a.name;
        self.mark(n);
        true
    }

    fn put_modifier(&mut self, n: &'static str, m: Modifier) {
        let Some(a) = self.list.iter_mut().find(|a| a.name == n) else {
            return;
        };
        match a.modifiers.iter_mut().find(|x| x.id == m.id) {
            Some(x) if *x == m => return,
            Some(x) => *x = m,
            None => a.modifiers.push(m),
        }
        self.mark(n);
    }

    /// Adds or replaces a transient modifier by id.
    pub fn add_modifier(&mut self, name: &str, m: Modifier) -> bool {
        let Some(n) = self.find(name).map(|a| a.name) else {
            return false;
        };
        self.permanent.retain(|(a, i)| *a != n || *i != m.id);
        self.put_modifier(n, m);
        true
    }

    /// Adds or replaces a modifier the save keeps.
    pub fn add_permanent_modifier(&mut self, name: &str, m: Modifier) -> bool {
        let Some(n) = self.find(name).map(|a| a.name) else {
            return false;
        };
        if !self.is_permanent(n, &m.id) {
            self.permanent.push((n, m.id.clone()));
        }
        self.put_modifier(n, m);
        true
    }

    /// True when the save keeps this modifier.
    pub fn is_permanent(&self, name: &str, id: &str) -> bool {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.permanent.iter().any(|(a, i)| *a == name && i == id)
    }

    /// Removes a modifier by id.
    pub fn remove_modifier(&mut self, name: &str, id: &str) -> bool {
        let Some(a) = self.find_mut(name) else {
            return false;
        };
        let before = a.modifiers.len();
        a.modifiers.retain(|m| m.id != id);
        let changed = a.modifiers.len() != before;
        let n = a.name;
        self.permanent.retain(|(a, i)| *a != n || i != id);
        if changed {
            self.mark(n);
        }
        changed
    }

    /// Modifier value by id.
    pub fn modifier(&self, name: &str, id: &str) -> Option<f64> {
        self.find(name)?
            .modifiers
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.amount)
    }

    fn snapshot(a: &Attribute) -> Option<AttributeSnapshot> {
        Some(AttributeSnapshot {
            attribute: attribute_id(a.name)?,
            base: a.base,
            modifiers: a
                .modifiers
                .iter()
                .map(|m| AttributeModifierEntry {
                    id: m.id.clone(),
                    amount: m.amount,
                    operation: match m.op {
                        ADD_VALUE => ModifierOperation::AddValue,
                        ADD_MULTIPLIED_BASE => ModifierOperation::AddMultipliedBase,
                        _ => ModifierOperation::AddMultipliedTotal,
                    },
                })
                .collect(),
        })
    }

    /// Packet with every attribute.
    pub fn full_packet(&self, entity_id: i32) -> UpdateAttributes {
        UpdateAttributes {
            entity_id,
            attributes: self
                .list
                .iter()
                .filter(|a| synced(a.name))
                .filter_map(Self::snapshot)
                .collect(),
        }
    }

    /// Packet with attributes changed since the last call.
    pub fn dirty_packet(&mut self, entity_id: i32) -> Option<UpdateAttributes> {
        if self.dirty.is_empty() {
            return None;
        }
        let names = std::mem::take(&mut self.dirty);
        Some(self.packet_of(entity_id, &names))
    }

    fn packet_of(&self, entity_id: i32, names: &[&'static str]) -> UpdateAttributes {
        let named = names
            .iter()
            .filter_map(|n| self.list.iter().find(|a| a.name == *n));
        UpdateAttributes {
            entity_id,
            attributes: named.filter_map(Self::snapshot).collect(),
        }
    }

    /// Packet for clients that start to watch and the changes for those that do.
    pub fn watched(
        &mut self,
        entity_id: i32,
        default: impl Fn(&str) -> Option<f64>,
    ) -> (Option<Bytes>, Option<Bytes>) {
        if self.unseen.is_empty() {
            return (self.shown.clone(), None);
        }
        let names = std::mem::take(&mut self.unseen);
        let news = Arc::new(self.packet_of(entity_id, &names).to_bytes());
        let special: Vec<&'static str> = self
            .list
            .iter()
            .filter(|a| synced(a.name))
            .filter(|a| !a.modifiers.is_empty() || default(a.name) != Some(a.base))
            .map(|a| a.name)
            .collect();
        self.shown =
            (!special.is_empty()).then(|| Arc::new(self.packet_of(entity_id, &special).to_bytes()));
        (self.shown.clone(), Some(news))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_amount_gives_the_lowest_value() {
        let mut a = Attributes::player();
        a.add_modifier(
            "max_health",
            Modifier {
                id: "x".into(),
                amount: f64::NAN,
                op: ADD_VALUE,
            },
        );
        assert_eq!(a.value("max_health"), range("max_health").0);
    }

    #[test]
    fn modifiers_follow_vanilla_order() {
        let mut a = Attributes::player();
        assert_eq!(a.value("movement_speed"), f64::from(0.1_f32));
        a.add_modifier(
            "movement_speed",
            Modifier {
                id: "minecraft:effect.speed".into(),
                amount: 0.4,
                op: ADD_MULTIPLIED_TOTAL,
            },
        );
        assert!((a.value("minecraft:movement_speed") - 0.14).abs() < 1e-8);
        let p = a.dirty_packet(1).unwrap();
        assert_eq!(p.attributes.len(), 1);
        assert!(a.dirty_packet(1).is_none());
        assert!(a.remove_modifier("movement_speed", "minecraft:effect.speed"));
        assert_eq!(a.value("movement_speed"), f64::from(0.1_f32));
    }

    #[test]
    fn watchers_hear_of_changes_and_later_ones_of_what_differs() {
        let mut a = Attributes::player();
        let default = |name: &str| Some(Attributes::player().base(name));
        assert_eq!(a.watched(1, default), (None, None));
        a.set_base("scale", 2.0);
        let (shown, news) = a.watched(1, default);
        assert!(shown.is_some() && shown == news);
        assert_eq!(a.watched(1, default), (shown, None));
        a.set_base("scale", 1.0);
        let (shown, news) = a.watched(1, default);
        assert!(shown.is_none() && news.is_some());
        a.set_base("attack_damage", 9.0);
        assert_eq!(a.watched(1, default), (None, None), "clients never know it");
    }

    #[test]
    fn permanent_modifiers_are_tracked_and_saved_like_vanilla() {
        let mut a = Attributes::player();
        let boost = Modifier {
            id: "plugin:boost".into(),
            amount: 4.0,
            op: ADD_VALUE,
        };
        assert!(a.add_permanent_modifier("minecraft:max_health", boost.clone()));
        assert!(a.is_permanent("max_health", "plugin:boost"));
        assert_eq!(a.value("max_health"), 24.0);
        // A transient modifier with the same id takes its place and is not kept.
        a.add_modifier("max_health", boost.clone());
        assert!(!a.is_permanent("max_health", "plugin:boost"));
        a.add_permanent_modifier("max_health", boost.clone());
        assert!(a.remove_modifier("max_health", "plugin:boost"));
        assert!(!a.is_permanent("max_health", "plugin:boost"));
        assert!(!a.add_permanent_modifier("no_such_attribute", boost.clone()));
        for op in [ADD_VALUE, ADD_MULTIPLIED_BASE, ADD_MULTIPLIED_TOTAL] {
            let m = Modifier {
                op,
                ..boost.clone()
            };
            assert_eq!(Modifier::from_nbt(&m.to_nbt()), Some(m));
        }
        let mut bad = boost.to_nbt();
        bad.insert("operation".into(), Tag::String("multiply".into()));
        assert_eq!(Modifier::from_nbt(&bad), None);
    }
}
