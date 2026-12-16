// Saved form of the blocks an item may break or be placed on.

use crate::item_components::{Reg, set_from_nbt, set_to_nbt};
use crate::item_nbt::{component_from_nbt, component_to_nbt};
use crate::item_sub::custom_data;
use magnetite_data::registries::{DATA_COMPONENT_PREDICATE_TYPE, DATA_COMPONENT_TYPE};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{
    BlockPredicate, ComponentMatchers, PartialPredicate, PropertyMatcher, TypedComponent,
    ValueMatcher,
};

/// Writes the predicates. A single one is not a list.
pub(crate) fn to_nbt(list: &[BlockPredicate]) -> Option<Tag> {
    let mut all = list.iter().map(one_to_nbt).collect::<Option<Vec<Tag>>>()?;
    if all.len() == 1 {
        return all.pop();
    }
    Some(Tag::List(all))
}

/// Reads the predicates.
pub(crate) fn from_nbt(t: &Tag) -> Option<Vec<BlockPredicate>> {
    match t {
        Tag::List(l) if l.is_empty() => None,
        Tag::List(l) => l.iter().map(|e| one_from_nbt(e.as_compound()?)).collect(),
        other => Some(vec![one_from_nbt(other.as_compound()?)?]),
    }
}

fn one_to_nbt(p: &BlockPredicate) -> Option<Tag> {
    let mut c = Compound::new();
    if let Some(blocks) = &p.blocks {
        c.insert("blocks".into(), set_to_nbt(blocks, Reg::Block)?);
    }
    if let Some(properties) = &p.properties {
        let state = properties
            .iter()
            .map(|m| (m.name.clone(), value_to_nbt(&m.value)))
            .collect();
        c.insert("state".into(), Tag::Compound(state));
    }
    if let Some(nbt) = &p.nbt {
        c.insert("nbt".into(), Tag::String(nbt.to_string()));
    }
    if !p.components.exact.is_empty() {
        let mut exact = Compound::new();
        for t in &p.components.exact {
            let name = DATA_COMPONENT_TYPE.name(t.kind as u32)?;
            exact.insert(name.to_owned(), component_to_nbt(name, &t.value)?);
        }
        c.insert("components".into(), Tag::Compound(exact));
    }
    if !p.components.partial.is_empty() {
        let mut partial = Compound::new();
        for t in &p.components.partial {
            partial.insert(partial_name(t)?.to_owned(), t.value.clone());
        }
        c.insert("predicates".into(), Tag::Compound(partial));
    }
    Some(Tag::Compound(c))
}

/// Name of a component predicate.
pub fn partial_name(p: &PartialPredicate) -> Option<&'static str> {
    let kind = u32::try_from(p.kind).ok()?;
    if p.is_predicate_type {
        DATA_COMPONENT_PREDICATE_TYPE.name(kind)
    } else {
        DATA_COMPONENT_TYPE.name(kind)
    }
}

fn value_to_nbt(v: &ValueMatcher) -> Tag {
    match v {
        ValueMatcher::Exact(v) => Tag::String(v.clone()),
        ValueMatcher::Ranged { min, max } => {
            let mut c = Compound::new();
            for (key, bound) in [("min", min), ("max", max)] {
                if let Some(v) = bound {
                    c.insert(key.into(), Tag::String(v.clone()));
                }
            }
            Tag::Compound(c)
        }
    }
}

fn one_from_nbt(c: &Compound) -> Option<BlockPredicate> {
    Some(BlockPredicate {
        blocks: match c.get("blocks") {
            Some(t) => Some(set_from_nbt(t, Reg::Block)?),
            None => None,
        },
        properties: match c.get("state") {
            Some(t) => Some(
                t.as_compound()?
                    .iter()
                    .map(|(name, v)| {
                        Some(PropertyMatcher {
                            name: name.clone(),
                            value: value_from_nbt(v)?,
                        })
                    })
                    .collect::<Option<_>>()?,
            ),
            None => None,
        },
        nbt: c.get("nbt").map(custom_data),
        components: ComponentMatchers {
            exact: entries(c.get("components"), |name, v| {
                Some(TypedComponent {
                    kind: DATA_COMPONENT_TYPE.id(name)? as i32,
                    value: component_from_nbt(name, v)?,
                })
            })?,
            partial: entries(c.get("predicates"), |name, v| {
                let own = DATA_COMPONENT_PREDICATE_TYPE.id(name);
                Some(PartialPredicate {
                    is_predicate_type: own.is_some(),
                    kind: own.or_else(|| DATA_COMPONENT_TYPE.id(name))? as i32,
                    value: v.clone(),
                })
            })?,
        },
    })
}

// Reads every entry of a map or nothing.
fn entries<T>(t: Option<&Tag>, read: impl Fn(&str, &Tag) -> Option<T>) -> Option<Vec<T>> {
    let Some(t) = t else {
        return Some(Vec::new());
    };
    t.as_compound()?
        .iter()
        .map(|(name, v)| {
            if name.contains(':') {
                read(name, v)
            } else {
                read(&format!("minecraft:{name}"), v)
            }
        })
        .collect()
}

fn value_from_nbt(t: &Tag) -> Option<ValueMatcher> {
    if let Some(v) = t.as_str() {
        return Some(ValueMatcher::Exact(v.to_owned()));
    }
    let bound = |key| {
        let held = t.as_compound()?.get(key)?;
        held.as_str().map(str::to_owned)
    };
    t.as_compound()?;
    Some(ValueMatcher::Ranged {
        min: bound("min"),
        max: bound("max"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compound(pairs: &[(&str, Tag)]) -> Tag {
        Tag::Compound(
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect(),
        )
    }

    fn round(t: &Tag) -> Option<Tag> {
        let value = component_from_nbt("minecraft:can_break", t)?;
        component_to_nbt("minecraft:can_break", &value)
    }

    #[test]
    fn predicates_survive_saving() {
        let stone = compound(&[("blocks", Tag::from("minecraft:stone"))]);
        let wheat = compound(&[
            ("blocks", Tag::from("minecraft:wheat")),
            (
                "state",
                compound(&[("age", compound(&[("min", Tag::from("3"))]))]),
            ),
        ]);
        let logs = compound(&[("blocks", Tag::from("#minecraft:logs"))]);
        let chest = compound(&[
            (
                "components",
                compound(&[("minecraft:max_damage", Tag::Int(4))]),
            ),
            (
                "predicates",
                compound(&[("minecraft:damage", compound(&[("damage", Tag::Int(1))]))]),
            ),
        ]);
        for one in [&stone, &wheat, &logs, &chest] {
            assert_eq!(round(one).as_ref(), Some(one));
        }
        let many = Tag::List(vec![stone.clone(), wheat]);
        assert_eq!(round(&many), Some(many));
        assert_eq!(round(&Tag::List(vec![stone.clone()])), Some(stone));
    }

    #[test]
    fn unknown_blocks_are_refused() {
        let bad = compound(&[("blocks", Tag::from("minecraft:nothing_like_it"))]);
        assert_eq!(round(&bad), None);
        assert_eq!(round(&Tag::List(Vec::new())), None);
    }
}
