// Block state tables, properties, tags and named blocks for the feature code.

use magnetite_data::blocks::{self, BlockInfo, Fluid};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// A range of global state ids owned by one block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateRange {
    /// First state id.
    pub first: u32,
    /// Number of states.
    pub count: u32,
    /// Default state id.
    pub def: u32,
}

impl StateRange {
    /// True when a state belongs to the block.
    #[inline]
    pub fn is(&self, state: u32) -> bool {
        state.wrapping_sub(self.first) < self.count
    }
}

fn block_table() -> &'static Vec<u16> {
    static T: OnceLock<Vec<u16>> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = vec![0u16; blocks::STATE_COUNT as usize];
        for (i, b) in blocks::BLOCKS.iter().enumerate() {
            for s in 0..b.state_count {
                t[(b.first_state + s) as usize] = i as u16;
            }
        }
        t
    })
}

/// Static info of the block of a state.
#[inline]
pub fn info(state: u32) -> &'static BlockInfo {
    &blocks::BLOCKS[block_table()[state as usize] as usize]
}

/// Registry name of the block of a state.
pub fn name(state: u32) -> &'static str {
    info(state).name
}

/// Range of a named block.
pub fn block(name: &str) -> StateRange {
    let b = blocks::by_name(name).unwrap_or_else(|| panic!("no block {name}"));
    StateRange {
        first: b.first_state,
        count: b.state_count,
        def: b.default_state,
    }
}

/// Default state of a named block.
pub fn default_of(name: &str) -> u32 {
    block(name).def
}

fn prop_stride(b: &BlockInfo, prop: usize) -> u32 {
    let mut stride = 1;
    for (_, vals) in &b.properties[prop + 1..] {
        stride *= vals.len() as u32;
    }
    stride
}

/// Value of a property of a state.
pub fn prop(state: u32, name: &str) -> Option<&'static str> {
    let b = info(state);
    let i = b.properties.iter().position(|(k, _)| *k == name)?;
    let vals = b.properties[i].1;
    let idx = state - b.first_state;
    Some(vals[((idx / prop_stride(b, i)) % vals.len() as u32) as usize])
}

/// True when the state has the property.
pub fn has_prop(state: u32, name: &str) -> bool {
    info(state).properties.iter().any(|(k, _)| *k == name)
}

/// State with a property set, unchanged when missing or invalid.
pub fn with(state: u32, name: &str, value: &str) -> u32 {
    let b = info(state);
    let Some(i) = b.properties.iter().position(|(k, _)| *k == name) else {
        return state;
    };
    let vals = b.properties[i].1;
    let Some(new) = vals.iter().position(|v| *v == value) else {
        return state;
    };
    let stride = prop_stride(b, i);
    let idx = state - b.first_state;
    let cur = (idx / stride) % vals.len() as u32;
    b.first_state + idx - cur * stride + new as u32 * stride
}

/// Boolean property value.
pub fn bool_prop(state: u32, name: &str) -> bool {
    prop(state, name) == Some("true")
}

/// State with a boolean property.
pub fn with_bool(state: u32, name: &str, v: bool) -> u32 {
    with(state, name, if v { "true" } else { "false" })
}

/// Integer property value.
pub fn int_prop(state: u32, name: &str) -> Option<i32> {
    prop(state, name)?.parse().ok()
}

/// State with an integer property.
pub fn with_int(state: u32, name: &str, v: i32) -> u32 {
    with(state, name, &v.to_string())
}

/// State copied with the properties of another state.
pub fn with_props_of(state: u32, other: u32) -> u32 {
    let ob = info(other);
    let mut s = state;
    for (k, _) in ob.properties {
        if let Some(v) = prop(other, k) {
            s = with(s, k, v);
        }
    }
    s
}

/// State from a block name and a property list.
pub fn state_of(name: &str, props: &[(&str, &str)]) -> u32 {
    let b = blocks::by_name(name).unwrap_or_else(|| panic!("no block {name}"));
    b.state_with(props).unwrap_or(b.default_state)
}

/// Parses a state from json, either a name or an object with a name and properties.
pub fn state_from_json(v: &serde_json::Value) -> u32 {
    use serde_json::Value;
    match v {
        Value::String(s) => default_of(s),
        Value::Object(o) => {
            let n = o
                .get("Name")
                .or_else(|| o.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("minecraft:air");
            let mut st = default_of(n);
            if let Some(Value::Object(ps)) = o.get("Properties").or_else(|| o.get("properties")) {
                for (k, pv) in ps {
                    let val = match pv {
                        Value::String(s) => s.clone(),
                        Value::Bool(b) => b.to_string(),
                        Value::Number(n) => n.to_string(),
                        _ => continue,
                    };
                    st = with(st, k, &val);
                }
            }
            st
        }
        _ => 0,
    }
}

/// Set of states of a block tag, cached.
pub fn tag(name: &str) -> &'static [bool] {
    static M: OnceLock<Mutex<HashMap<String, &'static [bool]>>> = OnceLock::new();
    let key = name.strip_prefix("minecraft:").unwrap_or(name);
    let mut m = M
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(t) = m.get(key) {
        return t;
    }
    let t: &'static [bool] = Box::leak(crate::grid::tag_states(key).into_boxed_slice());
    m.insert(key.to_owned(), t);
    t
}

/// Blocks of a tag in tag order with nested tags expanded in place.
pub fn tag_blocks_ordered(name: &str) -> Vec<String> {
    fn walk(name: &str, out: &mut Vec<String>, depth: u32) {
        if depth > 16 {
            return;
        }
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        let Some(v) = magnetite_data::files::data_json(&format!("tags/block/{short}.json")) else {
            return;
        };
        for e in v["values"].as_array().into_iter().flatten() {
            let id = match e {
                serde_json::Value::String(s) => s.as_str(),
                serde_json::Value::Object(o) => o
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                _ => "",
            };
            if let Some(t) = id.strip_prefix('#') {
                walk(t, out, depth + 1);
            } else if !id.is_empty() && !out.iter().any(|x| x == id) {
                out.push(id.to_owned());
            }
        }
    }
    let mut out = Vec::new();
    walk(name, &mut out, 0);
    out
}

/// States of named blocks and block tags.
pub fn state_set(ids: &[String]) -> Vec<bool> {
    let mut out = vec![false; blocks::STATE_COUNT as usize];
    for id in ids {
        if let Some(t) = id.strip_prefix('#') {
            for (i, b) in tag(t).iter().enumerate() {
                if *b {
                    out[i] = true;
                }
            }
        } else if let Some(b) = blocks::by_name(id) {
            for s in 0..b.state_count {
                out[(b.first_state + s) as usize] = true;
            }
        }
    }
    out
}

/// True for air states.
#[inline]
pub fn is_air(state: u32) -> bool {
    magnetite_world::is_air(state)
}

/// Fluid of a state.
#[inline]
pub fn fluid(state: u32) -> Fluid {
    blocks::fluid(state)
}

/// One wanted fluid state property, an exact value or a range with optional ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FluidWant {
    /// The value itself.
    Exact(String),
    /// Values from min to max.
    Range(Option<String>, Option<String>),
}

/// Reads the state object of a fluid predicate, like StatePropertiesPredicate.
pub fn fluid_wants(v: &serde_json::Value) -> Vec<(String, FluidWant)> {
    let Some(map) = v.as_object() else {
        return Vec::new();
    };
    let text =
        |v: Option<&serde_json::Value>| v.and_then(serde_json::Value::as_str).map(str::to_owned);
    map.iter()
        .map(|(k, w)| {
            let want = match w {
                serde_json::Value::Object(r) => {
                    FluidWant::Range(text(r.get("min")), text(r.get("max")))
                }
                other => FluidWant::Exact(text(Some(other)).unwrap_or_default()),
            };
            (k.clone(), want)
        })
        .collect()
}

/// Whether the fluid of a state has every wanted property, like StatePropertiesPredicate on a FluidState.
pub fn fluid_matches(state: u32, wants: &[(String, FluidWant)]) -> bool {
    wants.iter().all(|(name, want)| {
        let Some(have) = blocks::fluid_property(state, name) else {
            return false;
        };
        let parse = |v: &str| blocks::parse_fluid_property(name, v);
        match want {
            FluidWant::Exact(v) => parse(v) == Some(have),
            FluidWant::Range(min, max) => {
                min.as_deref()
                    .is_none_or(|m| parse(m).is_some_and(|m| have >= m))
                    && max
                        .as_deref()
                        .is_none_or(|m| parse(m).is_some_and(|m| have <= m))
            }
        }
    })
}

/// True when the state has a non empty fluid state.
#[inline]
pub fn has_fluid(state: u32) -> bool {
    fluid(state) != Fluid::None
}

/// True when the state holds water.
#[inline]
pub fn is_water_fluid(state: u32) -> bool {
    fluid(state) == Fluid::Water
}

/// True when the state holds lava.
#[inline]
pub fn is_lava_fluid(state: u32) -> bool {
    fluid(state) == Fluid::Lava
}

/// True when a block tag contains the state.
#[inline]
pub fn in_tag(tag_name: &str, state: u32) -> bool {
    tag(tag_name)[state as usize]
}

macro_rules! named {
    ($($f:ident => $n:expr),* $(,)?) => {
        /// Frequently used blocks.
        pub struct Ids { $(pub $f: StateRange),* }
        /// Table of frequently used blocks.
        pub fn ids() -> &'static Ids {
            static I: OnceLock<Ids> = OnceLock::new();
            I.get_or_init(|| Ids { $($f: block($n)),* })
        }
    };
}

named! {
    air => "minecraft:air", cave_air => "minecraft:cave_air", void_air => "minecraft:void_air",
    water => "minecraft:water", lava => "minecraft:lava", stone => "minecraft:stone",
    bedrock => "minecraft:bedrock", dirt => "minecraft:dirt", grass_block => "minecraft:grass_block",
    podzol => "minecraft:podzol", mycelium => "minecraft:mycelium", gravel => "minecraft:gravel",
    sand => "minecraft:sand", red_sand => "minecraft:red_sand", clay => "minecraft:clay",
    snow => "minecraft:snow", snow_block => "minecraft:snow_block", ice => "minecraft:ice",
    packed_ice => "minecraft:packed_ice", blue_ice => "minecraft:blue_ice",
    powder_snow => "minecraft:powder_snow", netherrack => "minecraft:netherrack",
    deepslate => "minecraft:deepslate", tuff => "minecraft:tuff", magma_block => "minecraft:magma_block",
    glowstone => "minecraft:glowstone", obsidian => "minecraft:obsidian", end_stone => "minecraft:end_stone",
    vine => "minecraft:vine", cactus => "minecraft:cactus", sugar_cane => "minecraft:sugar_cane",
    kelp => "minecraft:kelp", kelp_plant => "minecraft:kelp_plant", seagrass => "minecraft:seagrass",
    tall_seagrass => "minecraft:tall_seagrass", moss_block => "minecraft:moss_block",
    moss_carpet => "minecraft:moss_carpet", bamboo => "minecraft:bamboo", sea_pickle => "minecraft:sea_pickle",
    oak_log => "minecraft:oak_log", oak_leaves => "minecraft:oak_leaves", mud => "minecraft:mud",
    pointed_dripstone => "minecraft:pointed_dripstone", dripstone_block => "minecraft:dripstone_block",
    soul_sand => "minecraft:soul_sand", soul_soil => "minecraft:soul_soil", fire => "minecraft:fire",
    lily_pad => "minecraft:lily_pad", chest => "minecraft:chest", spawner => "minecraft:spawner",
    mossy_cobblestone => "minecraft:mossy_cobblestone", cobblestone => "minecraft:cobblestone",
    bone_block => "minecraft:bone_block", amethyst_block => "minecraft:amethyst_block",
    budding_amethyst => "minecraft:budding_amethyst", calcite => "minecraft:calcite",
    smooth_basalt => "minecraft:smooth_basalt", basalt => "minecraft:basalt",
    chorus_plant => "minecraft:chorus_plant", chorus_flower => "minecraft:chorus_flower",
    end_portal => "minecraft:end_portal", nether_wart_block => "minecraft:nether_wart_block",
    warped_wart_block => "minecraft:warped_wart_block", shroomlight => "minecraft:shroomlight",
    crimson_nylium => "minecraft:crimson_nylium", warped_nylium => "minecraft:warped_nylium",
    blackstone => "minecraft:blackstone", bubble_column => "minecraft:bubble_column",
    sculk => "minecraft:sculk", sculk_vein => "minecraft:sculk_vein", glow_lichen => "minecraft:glow_lichen",
    cave_vines => "minecraft:cave_vines", cave_vines_plant => "minecraft:cave_vines_plant",
    weeping_vines => "minecraft:weeping_vines", twisting_vines => "minecraft:twisting_vines",
    big_dripleaf => "minecraft:big_dripleaf", big_dripleaf_stem => "minecraft:big_dripleaf_stem",
    grass => "minecraft:short_grass", tall_grass => "minecraft:tall_grass", fern => "minecraft:fern",
    brown_mushroom => "minecraft:brown_mushroom", red_mushroom => "minecraft:red_mushroom",
    mushroom_stem => "minecraft:mushroom_stem", crimson_stem => "minecraft:crimson_stem",
    warped_stem => "minecraft:warped_stem", farmland => "minecraft:farmland", coarse_dirt => "minecraft:coarse_dirt",
    rooted_dirt => "minecraft:rooted_dirt", mangrove_roots => "minecraft:mangrove_roots",
    muddy_mangrove_roots => "minecraft:muddy_mangrove_roots", bee_nest => "minecraft:bee_nest",
    flowering_azalea => "minecraft:flowering_azalea", azalea => "minecraft:azalea",
    pale_moss_block => "minecraft:pale_moss_block", pale_moss_carpet => "minecraft:pale_moss_carpet",
    creaking_heart => "minecraft:creaking_heart", end_gateway => "minecraft:end_gateway",
    sandstone => "minecraft:sandstone", red_sandstone => "minecraft:red_sandstone",
    terracotta => "minecraft:terracotta", spore_blossom => "minecraft:spore_blossom",
    hanging_roots => "minecraft:hanging_roots", infested_stone => "minecraft:infested_stone",
    ancient_debris => "minecraft:ancient_debris", iron_bars => "minecraft:iron_bars",
}

/// Weighted pick from weights using one random int.
pub fn pick_weighted<R: crate::random::RandomSource>(weights: &[i32], r: &mut R) -> usize {
    let total: i32 = weights.iter().sum();
    let mut sel = r.next_int_bound(total);
    for (i, w) in weights.iter().enumerate() {
        sel -= *w;
        if sel < 0 {
            return i;
        }
    }
    weights.len() - 1
}
