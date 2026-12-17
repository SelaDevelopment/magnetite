// Attributes of a mob for plugins.

use crate::attributes::{
    ADD_MULTIPLIED_BASE, ADD_MULTIPLIED_TOTAL, ADD_VALUE, Attribute, Attributes, Bytes, Modifier,
};
use crate::entity::Entity;
use crate::ext::Ext;
use magnetite_nbt::{Compound, Tag};

/// Attributes a mob keeps as a field.
const FIELDS: &[&str] = &[
    "max_health",
    "movement_speed",
    "attack_damage",
    "gravity",
    "step_height",
    "jump_strength",
    "knockback_resistance",
    "safe_fall_distance",
    "fall_damage_multiplier",
    "follow_range",
];

fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn op_name(op: u8) -> &'static str {
    match op {
        ADD_VALUE => "add_value",
        ADD_MULTIPLIED_BASE => "add_multiplied_base",
        _ => "add_multiplied_total",
    }
}

fn op_of(name: &str) -> u8 {
    match name {
        "add_multiplied_base" => ADD_MULTIPLIED_BASE,
        "add_multiplied_total" => ADD_MULTIPLIED_TOTAL,
        _ => ADD_VALUE,
    }
}

impl<P> Entity<P> {
    // Live value of an attribute a field holds.
    fn field_value(&self, name: &str) -> Option<f64> {
        if name == "scale" {
            return Some(f64::from(self.scale));
        }
        let m = self.mob()?;
        Some(match name {
            "max_health" => f64::from(m.max_health),
            "movement_speed" => m.movement_speed(),
            "attack_damage" => f64::from(m.x.attack),
            "gravity" => m.gravity,
            "step_height" => f64::from(m.step_height),
            "jump_strength" => m.jump_strength,
            "knockback_resistance" => m.knockback_resistance,
            "safe_fall_distance" => m.safe_fall,
            "fall_damage_multiplier" => m.fall_multiplier,
            "follow_range" => m.follow_range,
            _ => return None,
        })
    }

    // The type defaults with the live field values as bases.
    fn fresh_attributes(&self) -> Attributes {
        let mut a = Attributes::of_defaults(self.kind.attributes);
        for name in FIELDS {
            if let Some(v) = self.field_value(name) {
                a.set_base(name, v);
            }
        }
        a
    }

    // The attributes that plugins or saved data changed.
    fn changed_attrs(&self) -> Option<&Attributes> {
        match self.stand() {
            Some(s) => s.attrs.as_deref(),
            None => self.mob()?.attrs.as_deref(),
        }
    }

    // The place of the changed attributes of a mob or an armor stand.
    fn attrs_slot(&mut self) -> Option<&mut Option<Box<Attributes>>> {
        if self.stand().is_some() {
            return match self.ext_mut() {
                Some(Ext::Stand(s)) => Some(&mut s.attrs),
                _ => None,
            };
        }
        self.mob_mut().map(|m| &mut m.attrs)
    }

    /// One attribute of a mob with its final value.
    pub fn mob_attribute(&self, name: &str) -> Option<(Attribute, f64)> {
        let name = short(name);
        if self.mob().is_none() && self.stand().is_none() {
            return None;
        }
        if let Some(a) = self.changed_attrs() {
            let at = a.all().iter().find(|x| x.name == name)?;
            return Some((at.clone(), a.value(name)));
        }
        let base = self
            .field_value(name)
            .or_else(|| self.kind.attribute(name))?;
        let fresh = Attributes::of_defaults(&[(name, base)]);
        let at = fresh.all().first()?.clone();
        let value = fresh.value(name);
        Some((at, value))
    }

    fn mob_attrs_mut(&mut self) -> Option<&mut Attributes> {
        if self.attrs_slot()?.is_none() {
            let fresh = self.fresh_attributes();
            *self.attrs_slot()? = Some(Box::new(fresh));
        }
        self.attrs_slot()?.as_deref_mut()
    }

    // Writes the final value of an attribute into the field the mob logic reads.
    fn sync_field(&mut self, name: &str) {
        if let Some(v) = self.changed_attrs().map(|a| a.value(name)) {
            self.write_field(name, v);
        }
    }

    /// Sets the value a mob has before its modifiers.
    pub(crate) fn set_own_value(&mut self, name: &str, v: f64) {
        if self.changed_attrs().is_some() {
            self.set_mob_attribute_base(name, v);
        } else {
            self.write_field(name, v);
        }
    }

    /// The movement speed before any modifier.
    pub(crate) fn own_speed(&self) -> f64 {
        match self.changed_attrs() {
            Some(a) => a.base("movement_speed"),
            None => self.mob().map_or(0.0, |m| m.movement_speed()),
        }
    }

    fn write_field(&mut self, name: &str, v: f64) {
        if name == "scale" {
            self.scale = v as f32;
            return;
        }
        if name == "max_health"
            && let Some(Ext::Stand(s)) = self.ext_mut()
        {
            s.health = s.health.min(v as f32);
        }
        let Some(m) = self.mob_mut() else {
            return;
        };
        match name {
            "max_health" => {
                m.max_health = v as f32;
                m.health = m.health.min(m.max_health);
            }
            "movement_speed" => m.set_cube_speed(v),
            "attack_damage" => m.x.attack = v as f32,
            "gravity" => m.gravity = v,
            "step_height" => m.step_height = v as f32,
            "jump_strength" => m.jump_strength = v,
            "knockback_resistance" => m.knockback_resistance = v,
            "safe_fall_distance" => m.safe_fall = v,
            "fall_damage_multiplier" => m.fall_multiplier = v,
            "follow_range" => m.follow_range = v,
            _ => {}
        }
    }

    /// Attribute packet for clients that start to watch and the changes for those that do.
    pub fn attribute_packets(&mut self) -> (Option<Bytes>, Option<Bytes>) {
        let (id, kind) = (self.id, self.kind);
        match self.attrs_slot().and_then(|slot| slot.as_deref_mut()) {
            Some(a) => a.watched(id, |name| kind.attribute(name)),
            None => (None, None),
        }
    }

    /// Sets the base value of a mob attribute.
    pub fn set_mob_attribute_base(&mut self, name: &str, value: f64) -> bool {
        let name = short(name);
        let done = self
            .mob_attrs_mut()
            .is_some_and(|a| a.has(name) && a.set_base(name, value));
        if done {
            self.sync_field(name);
        }
        done
    }

    /// Adds or replaces a transient modifier the save leaves out. False without such an attribute.
    pub fn add_mob_modifier(&mut self, name: &str, m: Modifier) -> bool {
        let name = short(name);
        let done = self
            .mob_attrs_mut()
            .is_some_and(|a| a.add_modifier(name, m));
        if done {
            self.sync_field(name);
        }
        done
    }

    /// Adds or replaces a modifier the save keeps. False without the attribute.
    pub fn add_mob_permanent_modifier(&mut self, name: &str, m: Modifier) -> bool {
        let name = short(name);
        let done = self
            .mob_attrs_mut()
            .is_some_and(|a| a.add_permanent_modifier(name, m));
        if done {
            self.sync_field(name);
        }
        done
    }

    /// Removes a modifier of a mob attribute by id.
    pub fn remove_mob_modifier(&mut self, name: &str, id: &str) -> bool {
        let name = short(name);
        let done = self
            .attrs_slot()
            .and_then(|slot| slot.as_deref_mut())
            .is_some_and(|a| a.remove_modifier(name, id));
        if done {
            self.sync_field(name);
        }
        done
    }

    /// Writes changed attributes in the vanilla list with permanent modifiers.
    pub(crate) fn save_mob_attrs(&self, tag: &mut Compound) {
        let Some(a) = self.changed_attrs() else {
            return;
        };
        let defaults = Attributes::of_defaults(self.kind.attributes);
        let mut list: Vec<Tag> = match tag.shift_remove("attributes") {
            Some(Tag::List(l)) => l,
            _ => Vec::new(),
        };
        for at in a.all() {
            let kept: Vec<&Modifier> = at
                .modifiers
                .iter()
                .filter(|m| a.is_permanent(at.name, &m.id))
                .collect();
            let changed = !kept.is_empty() || (at.base - defaults.base(at.name)).abs() > 1.0e-9;
            if !changed {
                continue;
            }
            let id = format!("minecraft:{}", at.name);
            list.retain(|t| {
                t.as_compound()
                    .and_then(|c| c.get("id"))
                    .and_then(Tag::as_str)
                    .is_none_or(|i| short(i) != at.name)
            });
            let mut c = Compound::new();
            c.insert("id".into(), Tag::String(id));
            c.insert("base".into(), Tag::Double(at.base));
            if !kept.is_empty() {
                let mods = kept
                    .iter()
                    .map(|m| {
                        let mut t = Compound::new();
                        t.insert("id".into(), Tag::String(m.id.clone()));
                        t.insert("amount".into(), Tag::Double(m.amount));
                        t.insert("operation".into(), Tag::String(op_name(m.op).into()));
                        Tag::Compound(t)
                    })
                    .collect();
                c.insert("modifiers".into(), Tag::List(mods));
            }
            list.push(Tag::Compound(c));
        }
        if !list.is_empty() {
            tag.insert("attributes".into(), Tag::List(list));
        }
    }

    /// Reads saved attribute modifiers and bases that differ from the type defaults.
    pub(crate) fn load_mob_attrs(&mut self, tag: &Compound) {
        let Some(Tag::List(list)) = tag.get("attributes") else {
            return;
        };
        let mut wanted = Vec::new();
        for c in list.iter().filter_map(Tag::as_compound) {
            let Some(id) = c.get("id").and_then(Tag::as_str) else {
                continue;
            };
            let base = match c.get("base") {
                Some(Tag::Double(v)) => Some(*v),
                Some(Tag::Float(v)) => Some(f64::from(*v)),
                _ => None,
            };
            let mods: Vec<Modifier> = match c.get("modifiers") {
                Some(Tag::List(l)) => l
                    .iter()
                    .filter_map(Tag::as_compound)
                    .filter_map(|m| {
                        Some(Modifier {
                            id: m.get("id")?.as_str()?.to_owned(),
                            amount: match m.get("amount")? {
                                Tag::Double(v) => *v,
                                Tag::Float(v) => f64::from(*v),
                                _ => return None,
                            },
                            op: op_of(m.get("operation").and_then(Tag::as_str).unwrap_or("")),
                        })
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let default = self.kind.attribute(id);
            let differs = base.is_some_and(|b| default.is_none_or(|d| (b - d).abs() > 1.0e-9));
            // Mobs load their health limit with their health.
            let loads = self.stand().is_some() || short(id) != "max_health";
            if !mods.is_empty() || differs && loads {
                wanted.push((short(id).to_owned(), base, mods));
            }
        }
        for (name, base, mods) in wanted {
            if let Some(b) = base {
                self.set_mob_attribute_base(&name, b);
            }
            // Saved modifiers come back permanent.
            for m in mods {
                self.add_mob_permanent_modifier(&name, m);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Modifier, Rng, Vec3, new_mob};
    use magnetite_nbt::Tag;

    #[test]
    fn mob_attributes_write_back_to_fields() {
        let kind = magnetite_data::entities::by_name("minecraft:zombie").unwrap();
        let mut e = new_mob(1, kind, Vec3::new(0.0, 64.0, 0.0), Rng::new(1)).unwrap();
        let (a, v) = e.mob_attribute("minecraft:max_health").unwrap();
        assert_eq!(a.base, 20.0);
        assert_eq!(v, 20.0);
        assert!(e.set_mob_attribute_base("max_health", 40.0));
        assert_eq!(e.mob().unwrap().max_health, 40.0);
        assert!(e.add_mob_modifier(
            "attack_damage",
            Modifier {
                id: "plugin:boost".into(),
                amount: 1.0,
                op: crate::ADD_MULTIPLIED_BASE,
            },
        ));
        let (a, v) = e.mob_attribute("attack_damage").unwrap();
        assert_eq!(a.modifiers.len(), 1);
        assert_eq!(v, 2.0 * a.base);
        assert_eq!(f64::from(e.mob().unwrap().x.attack), v);
        // A transient modifier is left out of the save.
        let mut tag = magnetite_nbt::Compound::new();
        e.save_mob_attrs(&mut tag);
        let mut back = new_mob(2, kind, Vec3::new(0.0, 64.0, 0.0), Rng::new(2)).unwrap();
        back.load_mob_attrs(&tag);
        assert_eq!(back.mob_attribute("attack_damage").unwrap().1, a.base);
        // A permanent one is kept and comes back permanent.
        assert!(e.add_mob_permanent_modifier(
            "attack_damage",
            Modifier {
                id: "plugin:boost".into(),
                amount: 1.0,
                op: crate::ADD_MULTIPLIED_BASE,
            },
        ));
        assert!(e.add_mob_modifier(
            "movement_speed",
            Modifier {
                id: "plugin:rush".into(),
                amount: 0.5,
                op: crate::ADD_MULTIPLIED_BASE,
            },
        ));
        let mut tag = magnetite_nbt::Compound::new();
        e.save_mob_attrs(&mut tag);
        let ids: Vec<&str> = match tag.get("attributes") {
            Some(Tag::List(l)) => l
                .iter()
                .filter_map(|t| t.as_compound()?.get("id")?.as_str())
                .collect(),
            _ => Vec::new(),
        };
        assert!(ids.contains(&"minecraft:attack_damage"), "{ids:?}");
        assert!(!ids.contains(&"minecraft:movement_speed"), "{ids:?}");
        let mut back = new_mob(3, kind, Vec3::new(0.0, 64.0, 0.0), Rng::new(3)).unwrap();
        back.load_mob_attrs(&tag);
        assert_eq!(back.mob_attribute("attack_damage").unwrap().1, v);
        let attack = |t: &magnetite_nbt::Compound| match t.get("attributes") {
            Some(Tag::List(l)) => l
                .iter()
                .find(|c| {
                    c.as_compound().and_then(|c| c.get("id")?.as_str())
                        == Some("minecraft:attack_damage")
                })
                .cloned(),
            _ => None,
        };
        let mut again = magnetite_nbt::Compound::new();
        back.save_mob_attrs(&mut again);
        assert_eq!(attack(&again), attack(&tag), "it stays permanent");
        assert!(back.remove_mob_modifier("attack_damage", "plugin:boost"));
        assert!(e.mob_attribute("not_an_attribute").is_none());
    }
}
