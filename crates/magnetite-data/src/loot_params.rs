#![doc = "Loot context parameter sets with their required and allowed keys, as loot tables name them."]
use std::collections::HashMap;
use std::sync::OnceLock;

static RAW: &str = include_str!(concat!(env!("OUT_DIR"), "/loot_param_sets.json"));

/// One parameter set with the namespaced ids of its keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParamSet {
    /// Namespaced id of the set.
    pub name: String,
    /// Keys a roll must have.
    pub required: Vec<String>,
    /// Keys a roll may have, the required ones included.
    pub allowed: Vec<String>,
}

struct Table {
    sets: HashMap<String, ParamSet>,
    default: String,
    empty: String,
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(RAW).expect("embedded loot param sets");
        let names = |o: &serde_json::Value, k: &str| -> Vec<String> {
            o[k].as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut sets = HashMap::new();
        for (name, o) in v["sets"].as_object().into_iter().flatten() {
            let set = ParamSet {
                name: name.clone(),
                required: names(o, "required"),
                allowed: names(o, "allowed"),
            };
            sets.insert(name.clone(), set);
        }
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
        Table {
            sets,
            default: text("default"),
            empty: text("empty"),
        }
    })
}

/// True when the data was extracted with the parameter sets.
pub fn known() -> bool {
    !table().sets.is_empty()
}

/// A set by id with or without the minecraft namespace.
pub fn by_name(name: &str) -> Option<&'static ParamSet> {
    let t = table();
    if name.contains(':') {
        t.sets.get(name)
    } else {
        t.sets.get(&format!("minecraft:{name}"))
    }
}

/// The set of a loot table type field, the default set when it is missing or unknown like the lenient codec.
pub fn of_type(kind: Option<&str>) -> Option<&'static ParamSet> {
    kind.and_then(by_name).or_else(|| by_name(&table().default))
}

/// The set of the empty loot table that stands in for a missing one.
pub fn empty() -> Option<&'static ParamSet> {
    by_name(&table().empty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chest_tables_need_an_origin() {
        if !known() {
            crate::skip_test("the loot param sets are missing, run cargo xtask extract");
            return;
        }
        let chest = of_type(Some("minecraft:chest")).unwrap();
        assert_eq!(chest.required, ["minecraft:origin"]);
        assert_eq!(chest.allowed, ["minecraft:origin", "minecraft:this_entity"]);
        assert_eq!(by_name("chest"), Some(chest));
        assert_eq!(of_type(Some("nope")).unwrap().name, "minecraft:generic");
        assert_eq!(of_type(None).unwrap().name, "minecraft:generic");
        assert!(empty().unwrap().allowed.is_empty());
    }
}
