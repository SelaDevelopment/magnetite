// Fixes for chunks saved by older versions.

use magnetite_nbt::{Compound, Tag};
use std::sync::OnceLock;

// Data version that dropped the liquid carvers and heightmaps statuses.
const FEWER_STATUSES_VERSION: i32 = 3450;
// Last data version that threw away saved light because the light engine changed.
const RELIGHT_VERSION: i32 = 4537;
// Data version that removed the block entity of beds.
const PLAIN_BEDS_VERSION: i32 = 4885;
// Data version that merged the noise, surface and carvers statuses into one terrain status.
const TERRAIN_STATUS_VERSION: i32 = 5013;
/// Data version that moved section biomes to noise biomes.
pub(crate) const NOISE_BIOMES_VERSION: i32 = 5116;
// Data version that marked old chunks for terrain blending.
pub(crate) const BLENDING_VERSION: i32 = 5122;
// Data version that removed the flowing fluid types.
const FLUID_RENAME_VERSION: i32 = 5123;

// Statuses whose chunks hold no biomes yet.
const WITHOUT_BIOMES: [&str; 4] = [
    "minecraft:empty",
    "minecraft:structure_starts",
    "minecraft:structure_references",
    "minecraft:noise_biomes",
];

// Statuses that never blend.
const SKIP_BLENDING: [&str; 5] = [
    "minecraft:empty",
    "minecraft:structure_starts",
    "minecraft:structure_references",
    "minecraft:noise_biomes",
    "minecraft:biomes",
];

// Every chunk status in generation order.
pub(crate) const ALL_STATUSES: [&str; 11] = [
    "minecraft:empty",
    "minecraft:structure_starts",
    "minecraft:structure_references",
    "minecraft:noise_biomes",
    "minecraft:biomes",
    "minecraft:terrain",
    "minecraft:features",
    "minecraft:initialize_light",
    "minecraft:light",
    "minecraft:spawn",
    "minecraft:full",
];

/// Data version a chunk was saved with.
pub(crate) fn data_version(tag: &Compound) -> i32 {
    tag.get("DataVersion").and_then(Tag::as_i64).unwrap_or(0) as i32
}

/// True for a chunk of 1.17 or older.
pub fn is_ancient(tag: &Compound) -> bool {
    tag.contains_key("Level")
}

/// True when a saved chunk needs the fixers before it reads in the current layout.
pub(crate) fn is_old(tag: &Compound) -> bool {
    data_version(tag) < FLUID_RENAME_VERSION
}

pub(crate) fn namespaced(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

fn str_of(tag: &Compound, key: &str) -> Option<String> {
    tag.get(key).and_then(Tag::as_str).map(namespaced)
}

/// Applies the chunk fixers from the saved data version on.
pub fn upgrade_chunk(tag: &mut Compound, overworld: bool) {
    let version = data_version(tag);
    if version >= FLUID_RENAME_VERSION {
        return;
    }
    if version < RELIGHT_VERSION {
        drop_light(tag);
    }
    fix_status(tag, version);
    if version < BLENDING_VERSION {
        blending_data(tag, overworld);
    }
    if let Some(Tag::List(list)) = tag.get_mut("block_entities") {
        list.retain(|b| !is_dropped(b, version));
    }
    rename_fluids(tag);
    rename_blocks(tag, version);
    tag.insert(
        "DataVersion".into(),
        Tag::Int(magnetite_data::version::DATA_VERSION),
    );
}

// True for a block entity of a type that went away after the version.
fn is_dropped(tag: &Tag, version: i32) -> bool {
    version < PLAIN_BEDS_VERSION
        && tag
            .as_compound()
            .and_then(|c| str_of(c, "id"))
            .is_some_and(|id| id.trim_start_matches("minecraft:") == "bed")
}

/// Hears the world and the block entities that an old chunk loses on load.
pub type DropListener = fn(u8, &[&Compound]);

static DROPS: OnceLock<DropListener> = OnceLock::new();

/// Sets the listener for block entities that old chunks lose.
pub fn on_dropped(listener: DropListener) {
    let _ = DROPS.set(listener);
}

/// Tells the listener what a chunk loses on load.
pub(crate) fn tell_dropped(tag: &Compound, dim: u8) {
    let (Some(tell), Some(Tag::List(list))) = (DROPS.get(), tag.get("block_entities")) else {
        return;
    };
    let version = data_version(tag);
    let lost: Vec<&Compound> = list
        .iter()
        .filter(|b| is_dropped(b, version))
        .filter_map(Tag::as_compound)
        .collect();
    if !lost.is_empty() {
        tell(dim, &lost);
    }
}

/// Brings the status and retrogen data of a chunk to the current layout with the sections they decide about.
pub(crate) fn fix_status(tag: &mut Compound, version: i32) {
    if version < FEWER_STATUSES_VERSION {
        drop_statuses(tag);
    }
    if version < TERRAIN_STATUS_VERSION {
        merge_terrain(tag);
    }
    if version < NOISE_BIOMES_VERSION {
        move_noise_biomes(tag);
    }
}

// Every old chunk is lit again.
fn drop_light(tag: &mut Compound) {
    tag.shift_remove("isLightOn");
    if let Some(Tag::List(sections)) = tag.get_mut("sections") {
        for s in sections {
            if let Tag::Compound(c) = s {
                c.shift_remove("BlockLight");
                c.shift_remove("SkyLight");
            }
        }
    }
}

// Two statuses went away.
fn drop_statuses(tag: &mut Compound) {
    fn rename(tag: &mut Compound, key: &str) {
        let renamed = match str_of(tag, key).as_deref() {
            Some("minecraft:liquid_carvers") => "minecraft:carvers",
            Some("minecraft:heightmaps") => "minecraft:spawn",
            _ => return,
        };
        tag.insert(key.into(), Tag::from(renamed));
    }
    rename(tag, "Status");
    if let Some(Tag::Compound(r)) = tag.get_mut("below_zero_retrogen") {
        rename(r, "target_status");
    }
}

// Carved chunks have terrain.
fn merge_terrain(tag: &mut Compound) {
    fn merged(status: &str) -> &str {
        match status {
            "minecraft:carvers" => "minecraft:terrain",
            "minecraft:noise" | "minecraft:surface" => "minecraft:biomes",
            s => s,
        }
    }
    let half_made = |status: &str| matches!(status, "minecraft:noise" | "minecraft:surface");
    let status = str_of(tag, "Status").unwrap_or_else(|| "minecraft:empty".into());
    tag.insert("Status".into(), Tag::from(merged(&status)));
    let target = match tag.get_mut("below_zero_retrogen") {
        Some(Tag::Compound(r)) => {
            let target = str_of(r, "target_status").unwrap_or_else(|| "minecraft:empty".into());
            r.insert("target_status".into(), Tag::from(merged(&target)));
            Some(target)
        }
        _ => None,
    };
    let half_target = target.as_deref().is_some_and(half_made);
    if !half_made(&status) && !half_target {
        return;
    }
    tag.shift_remove("Heightmaps");
    tag.shift_remove("blending_data");
    let only_below_zero = target.is_some() && !half_target;
    if let Some(Tag::List(sections)) = tag.get_mut("sections") {
        for s in sections {
            let Tag::Compound(c) = s else { continue };
            let y = c.get("Y").and_then(Tag::as_i64).unwrap_or(0);
            if y < 0 || !only_below_zero {
                c.shift_remove("block_states");
            }
        }
    }
}

// Moves section biomes to noise biomes and sends chunks with biomes back to rebuild them.
fn move_noise_biomes(tag: &mut Compound) {
    if let Some(Tag::List(sections)) = tag.get_mut("sections") {
        for s in sections {
            if let Tag::Compound(c) = s
                && let Some(b) = c.shift_remove("biomes")
            {
                c.insert("noise_biomes".into(), b);
            }
        }
    }
    if let Some(old) = tag.shift_remove("Status") {
        let fixed = match old.as_str().map(namespaced) {
            Some(s) if s == "minecraft:biomes" => Tag::from("minecraft:noise_biomes"),
            _ => old,
        };
        tag.insert("status".into(), fixed);
    }
    if let Some(r) = tag.shift_remove("below_zero_retrogen") {
        tag.insert("retrogen".into(), r);
    }
    let status = str_of(tag, "status").unwrap_or_else(|| "minecraft:empty".into());
    let needs_biomes = !WITHOUT_BIOMES.contains(&status.as_str());
    if let Some(Tag::Compound(retrogen)) = tag.get("retrogen") {
        let target = str_of(retrogen, "target_status").unwrap_or_else(|| "minecraft:empty".into());
        let rerun = statuses_to_rerun(&status, &target, needs_biomes);
        let mut retrogen = retrogen.clone();
        retrogen.insert(
            "statuses_to_rerun".into(),
            Tag::List(rerun.into_iter().map(Tag::from).collect()),
        );
        retrogen.insert("has_below_zero_retrogen".into(), Tag::from(true));
        if needs_biomes {
            tag.insert("status".into(), Tag::from("minecraft:noise_biomes"));
        }
        tag.insert("retrogen".into(), Tag::Compound(retrogen));
    } else if needs_biomes {
        tag.insert("status".into(), Tag::from("minecraft:noise_biomes"));
        let mut retrogen = Compound::new();
        retrogen.insert(
            "statuses_to_rerun".into(),
            Tag::List(vec![Tag::from("minecraft:biomes")]),
        );
        retrogen.insert("target_status".into(), Tag::from(status.as_str()));
        tag.insert("retrogen".into(), Tag::Compound(retrogen));
    }
}

// Statuses after the current one up to the target.
fn statuses_to_rerun(status: &str, target: &str, with_biomes: bool) -> Vec<&'static str> {
    let mut out = Vec::new();
    let mut collect = false;
    for s in ALL_STATUSES {
        if collect || (with_biomes && s == "minecraft:biomes") {
            out.push(s);
        }
        if s == target {
            break;
        }
        if s == status {
            collect = true;
        }
    }
    out
}

// Marks old overworld chunks past the biomes status so new terrain blends against them.
fn blending_data(tag: &mut Compound, overworld: bool) {
    tag.shift_remove("blending_data");
    let Some(status) = tag.get("status") else {
        return;
    };
    if !overworld {
        return;
    }
    let status = namespaced(status.as_str().unwrap_or("empty"));
    let range = if !SKIP_BLENDING.contains(&status.as_str()) {
        Some((-64, 384))
    } else if let Some(Tag::Compound(retrogen)) = tag.get("retrogen") {
        let target = namespaced(
            retrogen
                .get("target_status")
                .and_then(Tag::as_str)
                .unwrap_or("empty"),
        );
        let below_zero = retrogen
            .get("has_below_zero_retrogen")
            .and_then(Tag::as_i64)
            .is_some_and(|v| v != 0);
        match (SKIP_BLENDING.contains(&target.as_str()), below_zero) {
            (true, _) => None,
            (false, true) => Some((0, 256)),
            (false, false) => Some((-64, 384)),
        }
    } else {
        None
    };
    if let Some((min_y, height)) = range {
        let mut b = Compound::new();
        b.insert("min_section".into(), Tag::Int(min_y >> 4));
        b.insert("max_section".into(), Tag::Int((min_y + height) >> 4));
        tag.insert("blending_data".into(), Tag::Compound(b));
    }
}

// Flowing fluid names in fluid ticks became the names of their sources.
fn rename_fluids(tag: &mut Compound) {
    fn rename(list: Option<&mut Tag>) {
        let Some(Tag::List(list)) = list else { return };
        for t in list {
            let Tag::Compound(c) = t else { continue };
            let renamed = match c.get("i").and_then(Tag::as_str).map(namespaced).as_deref() {
                Some("minecraft:flowing_water") => "minecraft:water",
                Some("minecraft:flowing_lava") => "minecraft:lava",
                _ => continue,
            };
            c.insert("i".into(), Tag::from(renamed));
        }
    }
    rename(tag.get_mut("fluid_ticks"));
    if let Some(Tag::Compound(u)) = tag.get_mut("UpgradeData") {
        rename(u.get_mut("neighbor_fluid_ticks"));
    }
}

// Blocks that got another name since the version.
fn rename_blocks(tag: &mut Compound, version: i32) {
    let rename = |c: &mut Compound, key: &str| {
        let Some(name) = str_of(c, key) else { return };
        let now = magnetite_data::facts::renamed("minecraft:block", &name, version);
        if now != name {
            c.insert(key.into(), Tag::from(now));
        }
    };
    if let Some(Tag::List(sections)) = tag.get_mut("sections") {
        for s in sections {
            let Tag::Compound(section) = s else { continue };
            let Some(Tag::Compound(states)) = section.get_mut("block_states") else {
                continue;
            };
            if let Some(Tag::List(palette)) = states.get_mut("palette") {
                for entry in palette {
                    if let Tag::Compound(c) = entry {
                        rename(c, "Name");
                    }
                }
            }
        }
    }
    if let Some(Tag::List(ticks)) = tag.get_mut("block_ticks") {
        for t in ticks {
            if let Tag::Compound(c) = t {
                rename(c, "i");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(version: i32, status: &str) -> Compound {
        let mut section = Compound::new();
        let mut biomes = Compound::new();
        biomes.insert(
            "palette".into(),
            Tag::List(vec![Tag::from("minecraft:plains")]),
        );
        section.insert("biomes".into(), Tag::Compound(biomes));
        let mut tick = Compound::new();
        tick.insert("i".into(), Tag::from("minecraft:flowing_water"));
        let mut tag = Compound::new();
        tag.insert("DataVersion".into(), Tag::Int(version));
        tag.insert("Status".into(), Tag::from(status));
        tag.insert("sections".into(), Tag::List(vec![Tag::Compound(section)]));
        tag.insert("fluid_ticks".into(), Tag::List(vec![Tag::Compound(tick)]));
        tag
    }

    fn get<'a>(tag: &'a Compound, path: &[&str]) -> Option<&'a Tag> {
        let (last, head) = path.split_last()?;
        let mut c = tag;
        for k in head {
            c = c.get(*k)?.as_compound()?;
        }
        c.get(*last)
    }

    #[test]
    fn full_chunks_rebuild_biomes_and_blend() {
        let mut tag = chunk(4700, "minecraft:full");
        upgrade_chunk(&mut tag, true);
        assert_eq!(tag.get("Status"), None);
        assert_eq!(
            tag.get("status"),
            Some(&Tag::from("minecraft:noise_biomes"))
        );
        assert_eq!(
            get(&tag, &["retrogen", "target_status"]),
            Some(&Tag::from("minecraft:full"))
        );
        assert_eq!(
            get(&tag, &["retrogen", "statuses_to_rerun"]),
            Some(&Tag::List(vec![Tag::from("minecraft:biomes")]))
        );
        assert_eq!(
            get(&tag, &["blending_data", "min_section"]),
            Some(&Tag::Int(-4))
        );
        assert_eq!(
            get(&tag, &["blending_data", "max_section"]),
            Some(&Tag::Int(20))
        );
        let Some(Tag::List(sections)) = tag.get("sections") else {
            panic!("sections");
        };
        let s = sections[0].as_compound().unwrap();
        assert!(s.get("biomes").is_none() && s.get("noise_biomes").is_some());
        let Some(Tag::List(ticks)) = tag.get("fluid_ticks") else {
            panic!("ticks");
        };
        assert_eq!(
            ticks[0].as_compound().unwrap().get("i"),
            Some(&Tag::from("minecraft:water"))
        );
        assert_eq!(
            tag.get("DataVersion"),
            Some(&Tag::Int(magnetite_data::version::DATA_VERSION))
        );
    }

    #[test]
    fn blocks_get_their_current_names() {
        let palette = |names: &[&str]| {
            let entry = |n: &&str| {
                let mut c = Compound::new();
                c.insert("Name".into(), Tag::from(*n));
                Tag::Compound(c)
            };
            let mut states = Compound::new();
            states.insert(
                "palette".into(),
                Tag::List(names.iter().map(entry).collect()),
            );
            let mut section = Compound::new();
            section.insert("block_states".into(), Tag::Compound(states));
            Tag::List(vec![Tag::Compound(section)])
        };
        let mut tag = chunk(3465, "full");
        tag.insert(
            "sections".into(),
            palette(&["minecraft:grass", "minecraft:chain", "minecraft:stone"]),
        );
        upgrade_chunk(&mut tag, true);
        let Some(Tag::List(sections)) = tag.get("sections") else {
            panic!("sections");
        };
        let states = sections[0].as_compound().unwrap();
        let Some(Tag::List(names)) = get(states, &["block_states", "palette"]) else {
            panic!("palette");
        };
        let names: Vec<_> = names
            .iter()
            .filter_map(|e| e.as_compound()?.get("Name")?.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "minecraft:short_grass",
                "minecraft:iron_chain",
                "minecraft:stone"
            ]
        );
    }

    #[test]
    fn early_chunks_keep_their_status() {
        let mut tag = chunk(4700, "structure_starts");
        upgrade_chunk(&mut tag, true);
        assert_eq!(
            tag.get("status"),
            Some(&Tag::from("minecraft:structure_starts"))
        );
        assert!(tag.get("retrogen").is_none() && tag.get("blending_data").is_none());
        let mut tag = chunk(4700, "minecraft:biomes");
        upgrade_chunk(&mut tag, true);
        assert_eq!(
            tag.get("status"),
            Some(&Tag::from("minecraft:noise_biomes"))
        );
        assert!(tag.get("retrogen").is_none() && tag.get("blending_data").is_none());
    }

    // A chunk with light and a filled section above and below zero.
    fn lit_chunk(version: i32, status: &str, target: Option<&str>) -> Compound {
        let mut tag = chunk(version, status);
        let sections = [-1i8, 0]
            .map(|y| {
                let mut c = Compound::new();
                c.insert("Y".into(), Tag::Byte(y));
                c.insert("block_states".into(), Tag::Compound(Compound::new()));
                c.insert("BlockLight".into(), Tag::ByteArray(vec![0; 2048]));
                c.insert("SkyLight".into(), Tag::ByteArray(vec![0; 2048]));
                Tag::Compound(c)
            })
            .to_vec();
        tag.insert("sections".into(), Tag::List(sections));
        tag.insert("isLightOn".into(), Tag::from(true));
        tag.insert("Heightmaps".into(), Tag::Compound(Compound::new()));
        if let Some(t) = target {
            let mut r = Compound::new();
            r.insert("target_status".into(), Tag::from(t));
            tag.insert("below_zero_retrogen".into(), Tag::Compound(r));
        }
        upgrade_chunk(&mut tag, true);
        tag
    }

    // Which of the two sections still holds a value.
    fn sections_with(tag: &Compound, key: &str) -> Vec<bool> {
        let Some(Tag::List(l)) = tag.get("sections") else {
            panic!("sections");
        };
        l.iter()
            .map(|s| s.as_compound().unwrap().get(key).is_some())
            .collect()
    }

    #[test]
    fn dropped_statuses_take_the_one_before() {
        let tag = lit_chunk(2975, "minecraft:empty", Some("heightmaps"));
        assert_eq!(tag.get("status"), Some(&Tag::from("minecraft:empty")));
        assert_eq!(
            get(&tag, &["retrogen", "target_status"]),
            Some(&Tag::from("minecraft:spawn"))
        );
        assert_eq!(
            get(&tag, &["blending_data", "min_section"]),
            Some(&Tag::Int(0))
        );
        let tag = lit_chunk(3400, "liquid_carvers", None);
        assert_eq!(
            get(&tag, &["retrogen", "target_status"]),
            Some(&Tag::from("minecraft:terrain"))
        );
        assert_eq!(sections_with(&tag, "block_states"), [true, true]);
    }

    #[test]
    fn half_made_terrain_is_dropped() {
        for status in ["minecraft:noise", "surface"] {
            let tag = lit_chunk(5000, status, None);
            assert_eq!(
                tag.get("status"),
                Some(&Tag::from("minecraft:noise_biomes"))
            );
            assert!(tag.get("retrogen").is_none() && tag.get("Heightmaps").is_none());
            assert_eq!(sections_with(&tag, "block_states"), [false, false]);
        }
        let tag = lit_chunk(5000, "minecraft:surface", Some("minecraft:full"));
        assert_eq!(sections_with(&tag, "block_states"), [false, true]);
        let tag = lit_chunk(5000, "minecraft:empty", Some("minecraft:noise"));
        assert_eq!(sections_with(&tag, "block_states"), [false, false]);
        assert_eq!(
            get(&tag, &["retrogen", "target_status"]),
            Some(&Tag::from("minecraft:biomes"))
        );
        let tag = lit_chunk(5013, "minecraft:terrain", None);
        assert_eq!(sections_with(&tag, "block_states"), [true, true]);
    }

    #[test]
    fn light_of_older_engines_is_dropped() {
        let tag = lit_chunk(4536, "minecraft:full", None);
        assert_eq!(tag.get("isLightOn"), None);
        assert_eq!(sections_with(&tag, "SkyLight"), [false, false]);
        assert_eq!(sections_with(&tag, "BlockLight"), [false, false]);
        let tag = lit_chunk(4537, "minecraft:full", None);
        assert_eq!(tag.get("isLightOn"), Some(&Tag::from(true)));
        assert_eq!(sections_with(&tag, "SkyLight"), [true, true]);
    }

    #[test]
    fn other_dimensions_do_not_blend() {
        let mut tag = chunk(4700, "minecraft:full");
        upgrade_chunk(&mut tag, false);
        assert!(tag.get("blending_data").is_none());
        assert!(tag.get("retrogen").is_some());
    }

    #[test]
    fn below_zero_retrogen_merges() {
        let mut tag = chunk(4700, "minecraft:carvers");
        let mut r = Compound::new();
        r.insert("target_status".into(), Tag::from("minecraft:full"));
        tag.insert("below_zero_retrogen".into(), Tag::Compound(r));
        upgrade_chunk(&mut tag, true);
        assert_eq!(
            tag.get("status"),
            Some(&Tag::from("minecraft:noise_biomes"))
        );
        assert_eq!(
            get(&tag, &["retrogen", "has_below_zero_retrogen"]),
            Some(&Tag::from(true))
        );
        // The merged terrain status counts as reached.
        let rerun = [&ALL_STATUSES[4..5], &ALL_STATUSES[6..]].concat();
        assert_eq!(
            get(&tag, &["retrogen", "statuses_to_rerun"]),
            Some(&Tag::List(rerun.into_iter().map(Tag::from).collect()))
        );
        assert_eq!(
            get(&tag, &["blending_data", "min_section"]),
            Some(&Tag::Int(0))
        );
        assert_eq!(
            get(&tag, &["blending_data", "max_section"]),
            Some(&Tag::Int(16))
        );
    }

    #[test]
    fn old_beds_lose_their_block_entity() {
        let with_tiles = |version: i32| {
            let mut tag = chunk(version, "minecraft:full");
            let tile = |id: &str| {
                let mut c = Compound::new();
                c.insert("id".into(), Tag::from(id));
                Tag::Compound(c)
            };
            let tiles = vec![tile("minecraft:bed"), tile("minecraft:chest")];
            tag.insert("block_entities".into(), Tag::List(tiles));
            tag
        };
        let left = |tag: &Compound| match tag.get("block_entities") {
            Some(Tag::List(l)) => l.len(),
            _ => 0,
        };
        let mut old = with_tiles(PLAIN_BEDS_VERSION - 1);
        upgrade_chunk(&mut old, true);
        assert_eq!(left(&old), 1);
        let mut newer = with_tiles(PLAIN_BEDS_VERSION);
        upgrade_chunk(&mut newer, true);
        assert_eq!(left(&newer), 2);
    }

    #[test]
    fn current_chunks_stay_as_they_are() {
        let mut tag = chunk(magnetite_data::version::DATA_VERSION, "minecraft:full");
        let before = tag.clone();
        upgrade_chunk(&mut tag, true);
        assert_eq!(tag, before);
    }
}
