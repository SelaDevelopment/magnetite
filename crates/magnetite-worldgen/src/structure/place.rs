// Places template and jigsaw pieces into a chunk.

use super::events::{PlacedBy, Placement};
use super::geom::{BoundingBox, Mirror, Pos, Rotation, transform};
use super::jigsaw::{Element, PoolPiece, Projection, SingleElement};
use super::legacy::template_piece::Ignore;
use super::level::{BlockEntity, EntitySpawn, FeatureRunner, HeightProvider, Level, Placed};
use super::states;
use super::template::{BlockInfo, Template};
use super::{Piece, PieceData, StructureGenerator, StructureStart};
use crate::generator::HeightmapKind;
use crate::random::{LegacyRandomSource, Random, RandomSource, WorldgenRandom, mth_get_seed};
use crate::shape::{Cells, update_edges, update_from_neighbours};
use magnetite_block::ticking::fluid::fluid_of;
use magnetite_nbt::{Compound, Tag};
use magnetite_world::Chunk;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

type Names = HashSet<String>;

/// A parsed structure processor.
#[derive(Debug, Clone)]
pub enum Processor {
    /// Drops listed blocks.
    BlockIgnore(Vec<String>),
    /// Replaces jigsaw blocks by their final state.
    JigsawReplacement,
    /// Moves blocks to the terrain height.
    Gravity(i32),
    /// Rule based replacement.
    Rule(Vec<Rule>),
    /// Randomly drops blocks.
    BlockRot(f32, Option<Names>),
    /// Keeps listed blocks in the world.
    Protected(Names),
    /// Applies a delegate to a limited number of blocks.
    Capped(Box<Processor>, i32),
    /// Ages stone blocks of ruined portals with the given mossiness.
    BlockAge(f32),
    /// Keeps lava where a non full block would replace it.
    LavaSubmerged,
    /// Replaces stone blocks by blackstone variants.
    BlackstoneReplace,
    /// Does nothing.
    Nop,
}

/// A replacement rule.
#[derive(Debug, Clone)]
pub struct Rule {
    input: Test,
    location: Test,
    pos: PosTest,
    output: u32,
    loot: Option<String>,
}

#[derive(Debug, Clone)]
enum Test {
    Always,
    Block(String),
    State(u32),
    Tag(Names),
    RandomBlock(String, f32),
    RandomState(u32, f32),
}

#[derive(Debug, Clone)]
enum PosTest {
    Always,
    Linear {
        axis: bool,
        min_chance: f32,
        max_chance: f32,
        min_dist: i32,
        max_dist: i32,
        axis_xyz: u8,
    },
}

fn strip(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// Parses a state given as text with its properties in brackets or as an object.
pub fn parse_state(v: &Value) -> u32 {
    match v {
        Value::String(s) => parse_state_text(s),
        Value::Object(o) => {
            let name = o
                .get("Name")
                .or_else(|| o.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("minecraft:air");
            let props: Vec<(String, String)> = o
                .get("Properties")
                .or_else(|| o.get("properties"))
                .and_then(Value::as_object)
                .map(|p| {
                    p.iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                        .collect()
                })
                .unwrap_or_default();
            let refs: Vec<(&str, &str)> = props
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            states::state_with(name, &refs)
        }
        _ => 0,
    }
}

/// Parses a state from text with optional bracket properties.
pub fn parse_state_text(s: &str) -> u32 {
    let (name, props) = match s.split_once('[') {
        Some((n, rest)) => (n, rest.trim_end_matches(']')),
        None => (s, ""),
    };
    let pairs: Vec<(&str, &str)> = props.split(',').filter_map(|p| p.split_once('=')).collect();
    states::state_with(name, &pairs)
}

static TAGS: OnceLock<Mutex<HashMap<String, Names>>> = OnceLock::new();

/// Drops the block tags read so far.
pub(crate) fn forget_tags() {
    if let Some(tags) = TAGS.get() {
        tags.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

pub(super) fn block_tag(name: &str) -> Names {
    let cache = TAGS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(n) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(name) {
        return n.clone();
    }
    let mut out = Names::new();
    collect_tag(name, &mut out, 0);
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(name.to_owned(), out.clone());
    out
}

fn collect_tag(name: &str, out: &mut Names, depth: u32) {
    if depth > 16 {
        return;
    }
    let Some(v) = magnetite_data::files::data_json(&format!("tags/block/{}.json", strip(name)))
    else {
        return;
    };
    for e in v
        .get("values")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = e
            .as_str()
            .or_else(|| e.get("id").and_then(Value::as_str))
            .unwrap_or("");
        if let Some(t) = id.strip_prefix('#') {
            collect_tag(t, out, depth + 1);
        } else if !id.is_empty() {
            out.insert(format!("minecraft:{}", strip(id)));
        }
    }
}

fn block_set(v: Option<&Value>) -> Names {
    match v {
        Some(Value::String(s)) => match s.strip_prefix('#') {
            Some(t) => block_tag(t),
            None => [format!("minecraft:{}", strip(s))].into_iter().collect(),
        },
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_str)
            .map(|s| format!("minecraft:{}", strip(s)))
            .collect(),
        _ => Names::new(),
    }
}

fn parse_test(v: &Value) -> Test {
    let ty = v
        .get("predicate_type")
        .and_then(Value::as_str)
        .map_or("", strip);
    let block = || {
        format!(
            "minecraft:{}",
            strip(v.get("block").and_then(Value::as_str).unwrap_or(""))
        )
    };
    let prob = || v.get("probability").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    match ty {
        "block_match" => Test::Block(block()),
        "blockstate_match" => {
            Test::State(parse_state(v.get("block_state").unwrap_or(&Value::Null)))
        }
        "tag_match" => Test::Tag(block_tag(
            v.get("tag").and_then(Value::as_str).unwrap_or(""),
        )),
        "random_block_match" => Test::RandomBlock(block(), prob()),
        "random_blockstate_match" => Test::RandomState(
            parse_state(v.get("block_state").unwrap_or(&Value::Null)),
            prob(),
        ),
        _ => Test::Always,
    }
}

fn parse_pos_test(v: Option<&Value>) -> PosTest {
    let Some(v) = v else { return PosTest::Always };
    let ty = v
        .get("predicate_type")
        .and_then(Value::as_str)
        .map_or("", strip);
    let f = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let i = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0) as i32;
    match ty {
        "linear_pos" | "axis_aligned_linear_pos" => PosTest::Linear {
            axis: ty == "axis_aligned_linear_pos",
            min_chance: f("min_chance"),
            max_chance: f("max_chance"),
            min_dist: i("min_dist"),
            max_dist: i("max_dist"),
            axis_xyz: match v.get("axis").and_then(Value::as_str) {
                Some("x") => 0,
                Some("z") => 2,
                _ => 1,
            },
        },
        _ => PosTest::Always,
    }
}

fn parse_processor(v: &Value) -> Processor {
    let ty = v
        .get("processor_type")
        .and_then(Value::as_str)
        .map_or("", strip);
    match ty {
        "rule" => Processor::Rule(
            v.get("rules")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|r| Rule {
                    input: parse_test(r.get("input_predicate").unwrap_or(&Value::Null)),
                    location: parse_test(r.get("location_predicate").unwrap_or(&Value::Null)),
                    pos: parse_pos_test(r.get("position_predicate")),
                    output: parse_state(r.get("output_state").unwrap_or(&Value::Null)),
                    loot: r
                        .get("block_entity_modifier")
                        .filter(|m| {
                            m.get("type").and_then(Value::as_str).map(strip) == Some("append_loot")
                        })
                        .and_then(|m| m.get("loot_table").and_then(Value::as_str))
                        .map(|t| format!("minecraft:{}", strip(t))),
                })
                .collect(),
        ),
        "block_rot" => Processor::BlockRot(
            v.get("integrity").and_then(Value::as_f64).unwrap_or(1.0) as f32,
            v.get("rottable_blocks").map(|b| block_set(Some(b))),
        ),
        "protected_blocks" => Processor::Protected(block_set(v.get("value"))),
        "gravity" => {
            Processor::Gravity(v.get("offset").and_then(Value::as_i64).unwrap_or(0) as i32)
        }
        "capped" => Processor::Capped(
            Box::new(v.get("delegate").map_or(Processor::Nop, parse_processor)),
            v.get("limit")
                .and_then(|l| {
                    l.as_i64()
                        .or_else(|| l.get("value").and_then(Value::as_i64))
                        .or_else(|| l.get("max_inclusive").and_then(Value::as_i64))
                })
                .unwrap_or(0) as i32,
        ),
        _ => Processor::Nop,
    }
}

/// Loads a processor list by name or inline definition.
pub fn load_processors(v: &Value) -> Vec<Processor> {
    let list = match v {
        Value::String(name) => magnetite_data::files::data_json(&format!(
            "worldgen/processor_list/{}.json",
            strip(name)
        )),
        Value::Object(_) => Some(v.clone()),
        _ => None,
    };
    let Some(list) = list else { return Vec::new() };
    let arr = list.get("processors").cloned().unwrap_or(list);
    arr.as_array()
        .map(|a| a.iter().map(parse_processor).collect())
        .unwrap_or_default()
}

/// Settings used while placing one template.
pub struct Settings {
    pub rotation: Rotation,
    pub mirror: Mirror,
    pub pivot: Pos,
    /// Processors in order.
    pub processors: Vec<Processor>,
    /// True when waterlogging applies.
    pub waterlogging: bool,
    /// True when shapes of the blocks are already right.
    pub known_shape: bool,
    /// True when template entities are not placed.
    pub ignore_entities: bool,
    /// True when template mobs roll their looks and gear.
    pub finalize_entities: bool,
}

struct Pb {
    pos: Pos,
    state: u32,
    nbt: Option<Arc<Compound>>,
    local: Pos,
}

struct Env {
    reference: Pos,
    position: Pos,
}

fn pos_random(p: Pos) -> Random {
    Random::Legacy(LegacyRandomSource::new(mth_get_seed(p.0, p.1, p.2)))
}

fn test_matches(t: &Test, s: u32, r: &mut Random) -> bool {
    match t {
        Test::Always => true,
        Test::Block(b) => states::block_name(s) == b,
        Test::State(x) => *x == s,
        Test::Tag(set) => set.contains(states::block_name(s)),
        Test::RandomBlock(b, p) => states::block_name(s) == b && r.next_float() < *p,
        Test::RandomState(x, p) => *x == s && r.next_float() < *p,
    }
}

fn pos_matches(t: &PosTest, pos: Pos, reference: Pos, r: &mut Random) -> bool {
    match t {
        PosTest::Always => true,
        PosTest::Linear {
            axis,
            min_chance,
            max_chance,
            min_dist,
            max_dist,
            axis_xyz,
        } => {
            let d = if *axis {
                let a = match axis_xyz {
                    0 => 0,
                    2 => 2,
                    _ => 1,
                };
                let v = [
                    pos.0 - reference.0,
                    pos.1 - reference.1,
                    pos.2 - reference.2,
                ][a];
                v.abs()
            } else {
                (pos.0 - reference.0).abs()
                    + (pos.1 - reference.1).abs()
                    + (pos.2 - reference.2).abs()
            };
            let chance = if d <= *min_dist {
                *min_chance
            } else if d >= *max_dist {
                *max_chance
            } else {
                min_chance
                    + (max_chance - min_chance) * (d - min_dist) as f32
                        / (max_dist - min_dist) as f32
            };
            r.next_float() < chance
        }
    }
}

fn apply(p: &Processor, b: Pb, level: &Level<'_, '_>, env: &Env) -> Option<Pb> {
    match p {
        Processor::Nop | Processor::Capped(..) => Some(b),
        Processor::BlockAge(m) => Some(block_age(b, *m)),
        Processor::LavaSubmerged => {
            let was_lava = states::is_block(level.get(b.pos.0, b.pos.1, b.pos.2), "lava");
            if was_lava && !is_full_shape(b.state) {
                Some(Pb {
                    state: states::state("minecraft:lava"),
                    ..b
                })
            } else {
                Some(b)
            }
        }
        Processor::BlackstoneReplace => Some(blackstone(b)),
        Processor::BlockIgnore(names) => {
            if names.iter().any(|n| states::block_name(b.state) == n) {
                None
            } else {
                Some(b)
            }
        }
        Processor::JigsawReplacement => {
            if !states::is_block(b.state, "jigsaw") {
                return Some(b);
            }
            let text = b
                .nbt
                .as_ref()
                .and_then(|n| n.get("final_state"))
                .and_then(Tag::as_str)
                .unwrap_or("minecraft:air");
            let s = parse_state_text(text);
            if states::is_block(s, "structure_void") {
                None
            } else {
                Some(Pb {
                    state: s,
                    nbt: None,
                    ..b
                })
            }
        }
        Processor::Gravity(offset) => {
            let (x, z) = (b.pos.0, b.pos.2);
            let h = level.height(HeightmapKind::WorldSurfaceWg, x, z);
            Some(Pb {
                pos: (x, h + offset + b.local.1, z),
                ..b
            })
        }
        Processor::Rule(rules) => {
            let mut r = pos_random(b.pos);
            let current = level.get(b.pos.0, b.pos.1, b.pos.2);
            for rule in rules {
                if test_matches(&rule.input, b.state, &mut r)
                    && test_matches(&rule.location, current, &mut r)
                    && pos_matches(&rule.pos, b.pos, env.reference, &mut r)
                {
                    let nbt = match &rule.loot {
                        Some(table) => {
                            let mut c = b.nbt.as_deref().cloned().unwrap_or_default();
                            c.insert("LootTable".into(), Tag::String(table.clone()));
                            c.insert("LootTableSeed".into(), Tag::Long(r.next_long()));
                            Some(Arc::new(c))
                        }
                        None => b.nbt.clone(),
                    };
                    return Some(Pb {
                        state: rule.output,
                        nbt,
                        ..b
                    });
                }
            }
            Some(b)
        }
        Processor::BlockRot(integrity, rottable) => {
            let mut r = pos_random(b.pos);
            let applies = rottable
                .as_ref()
                .is_none_or(|s| s.contains(states::block_name(b.state)));
            if applies && r.next_float() > *integrity {
                None
            } else {
                Some(b)
            }
        }
        Processor::Protected(set) => {
            if set.contains(states::block_name(level.get(b.pos.0, b.pos.1, b.pos.2))) {
                None
            } else {
                Some(b)
            }
        }
    }
}

fn is_full_shape(state: u32) -> bool {
    let b = magnetite_data::blocks::collision_boxes(state);
    b.len() == 1 && b[0] == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]
}

fn has_tag(state: u32, tag: &str) -> bool {
    block_tag(tag).contains(states::block_name(state))
}

// Random facing and half of a stair block like the block age processor.
fn random_stairs(name: &str, r: &mut Random) -> u32 {
    let facing = ["north", "east", "south", "west"][r.next_int_bound(4) as usize];
    let half = ["top", "bottom"][r.next_int_bound(2) as usize];
    states::state_with(name, &[("facing", facing), ("half", half)])
}

fn block_age(b: Pb, mossiness: f32) -> Pb {
    let mut r = pos_random(b.pos);
    let state = b.state;
    let name = states::block_name(state);
    let new = if matches!(
        name,
        "minecraft:stone_bricks" | "minecraft:stone" | "minecraft:chiseled_stone_bricks"
    ) {
        if r.next_float() >= 0.5 {
            None
        } else {
            let plain = [
                states::state("minecraft:cracked_stone_bricks"),
                random_stairs("minecraft:stone_brick_stairs", &mut r),
            ];
            let mossy = [
                states::state("minecraft:mossy_stone_bricks"),
                random_stairs("minecraft:mossy_stone_brick_stairs", &mut r),
            ];
            let pick = if r.next_float() < mossiness {
                mossy
            } else {
                plain
            };
            Some(pick[r.next_int_bound(2) as usize])
        }
    } else if has_tag(state, "stairs") {
        if r.next_float() >= 0.5 {
            None
        } else {
            let plain = [
                states::state("minecraft:stone_slab"),
                states::state("minecraft:stone_brick_slab"),
            ];
            let mossy = [
                states::with_properties_of("minecraft:mossy_stone_brick_stairs", state),
                states::state("minecraft:mossy_stone_brick_slab"),
            ];
            let pick = if r.next_float() < mossiness {
                mossy
            } else {
                plain
            };
            Some(pick[r.next_int_bound(2) as usize])
        }
    } else if has_tag(state, "slabs") {
        (r.next_float() < mossiness)
            .then(|| states::with_properties_of("minecraft:mossy_stone_brick_slab", state))
    } else if has_tag(state, "walls") {
        (r.next_float() < mossiness)
            .then(|| states::with_properties_of("minecraft:mossy_stone_brick_wall", state))
    } else if name == "minecraft:obsidian" {
        (r.next_float() < 0.15).then(|| states::state("minecraft:crying_obsidian"))
    } else {
        None
    };
    match new {
        Some(state) => Pb { state, ..b },
        None => b,
    }
}

fn blackstone(b: Pb) -> Pb {
    let to = match states::block_name(b.state) {
        "minecraft:cobblestone" | "minecraft:mossy_cobblestone" => "blackstone",
        "minecraft:stone" => "polished_blackstone",
        "minecraft:stone_bricks" | "minecraft:mossy_stone_bricks" => "polished_blackstone_bricks",
        "minecraft:cobblestone_stairs" | "minecraft:mossy_cobblestone_stairs" => {
            "blackstone_stairs"
        }
        "minecraft:stone_stairs" => "polished_blackstone_stairs",
        "minecraft:stone_brick_stairs" | "minecraft:mossy_stone_brick_stairs" => {
            "polished_blackstone_brick_stairs"
        }
        "minecraft:cobblestone_slab" | "minecraft:mossy_cobblestone_slab" => "blackstone_slab",
        "minecraft:smooth_stone_slab" | "minecraft:stone_slab" => "polished_blackstone_slab",
        "minecraft:stone_brick_slab" | "minecraft:mossy_stone_brick_slab" => {
            "polished_blackstone_brick_slab"
        }
        "minecraft:stone_brick_wall" | "minecraft:mossy_stone_brick_wall" => {
            "polished_blackstone_brick_wall"
        }
        "minecraft:cobblestone_wall" | "minecraft:mossy_cobblestone_wall" => "blackstone_wall",
        "minecraft:chiseled_stone_bricks" => "chiseled_polished_blackstone",
        "minecraft:cracked_stone_bricks" => "cracked_polished_blackstone_bricks",
        "minecraft:iron_bars" => "iron_chain",
        _ => return b,
    };
    let name = format!("minecraft:{to}");
    let mut s = states::state(&name);
    for p in ["facing", "half", "type"] {
        if let Some(v) = states::get(b.state, p) {
            s = states::set(s, p, v);
        }
    }
    Pb { state: s, ..b }
}

impl Rule {
    /// Sets the loot table appended to the block entity.
    pub(super) fn set_loot(&mut self, table: &str) {
        self.loot = Some(table.to_owned());
    }
}

/// Rule replacing one block by another.
pub(super) fn replace_rule(from: &str, chance: Option<f32>, to: &str) -> Rule {
    Rule {
        input: match chance {
            Some(p) => Test::RandomBlock(from.into(), p),
            None => Test::Block(from.into()),
        },
        location: Test::Always,
        pos: PosTest::Always,
        output: states::state(to),
        loot: None,
    }
}

/// Processors of a ruined portal in vanilla order.
pub(super) fn portal_processors(
    air_pocket: bool,
    cold: bool,
    on_ocean_floor: bool,
    mossiness: f32,
    blackstone: bool,
) -> Vec<Processor> {
    let ignore = if air_pocket {
        Ignore::StructureBlock
    } else {
        Ignore::StructureAndAir
    };
    let mut rules = vec![replace_rule(
        "minecraft:gold_block",
        Some(0.3),
        "minecraft:air",
    )];
    rules.push(if on_ocean_floor {
        replace_rule("minecraft:lava", None, "minecraft:magma_block")
    } else if cold {
        replace_rule("minecraft:lava", None, "minecraft:netherrack")
    } else {
        replace_rule("minecraft:lava", Some(0.2), "minecraft:magma_block")
    });
    if !cold {
        rules.push(replace_rule(
            "minecraft:netherrack",
            Some(0.07),
            "minecraft:magma_block",
        ));
    }
    let mut out = vec![
        Processor::BlockIgnore(ignore_list(ignore)),
        Processor::Rule(rules),
        Processor::BlockAge(mossiness),
        Processor::Protected(block_tag("features_cannot_replace")),
        Processor::LavaSubmerged,
    ];
    if blackstone {
        out.push(Processor::BlackstoneReplace);
    }
    out.push(Processor::JigsawReplacement);
    out
}

// True for a dry block that takes water.
fn may_hold_water(s: u32) -> bool {
    states::get(s, "waterlogged") == Some("false") && states::get(s, "type") != Some("double")
}

fn finalize_capped(
    procs: &[Processor],
    originals: &[Pb],
    processed: &mut [Pb],
    level: &Level<'_, '_>,
    env: &Env,
) {
    let seed = level.sg.seed();
    for p in procs {
        let Processor::Capped(delegate, limit) = p else {
            continue;
        };
        if *limit == 0 || processed.is_empty() || originals.len() != processed.len() {
            continue;
        }
        let mut r = Random::new(true, seed).fork_positional().at(
            env.position.0,
            env.position.1,
            env.position.2,
        );
        let max = (*limit).min(processed.len() as i32);
        if max < 1 {
            continue;
        }
        let mut idx: Vec<usize> = (0..processed.len()).collect();
        super::geom::shuffle(&mut idx, &mut r);
        let mut replaced = 0;
        for i in idx {
            if replaced >= max {
                break;
            }
            let cur = &processed[i];
            let copy = Pb {
                pos: cur.pos,
                state: cur.state,
                nbt: cur.nbt.clone(),
                local: originals[i].local,
            };
            if let Some(n) = apply(delegate, copy, level, env)
                && (n.state != cur.state || n.pos != cur.pos)
            {
                replaced += 1;
                processed[i] = n;
            }
        }
    }
}

// Vector transform of the structure template.
fn transform_vec(p: (f64, f64, f64), mirror: Mirror, rot: Rotation, pivot: Pos) -> (f64, f64, f64) {
    let (mut x, y, mut z) = p;
    let mut mirrored = true;
    match mirror {
        Mirror::LeftRight => z = 1.0 - z,
        Mirror::FrontBack => x = 1.0 - x,
        Mirror::None => mirrored = false,
    }
    let (px, pz) = (f64::from(pivot.0), f64::from(pivot.2));
    match rot {
        Rotation::Ccw90 => (px - pz + z, y, px + pz + 1.0 - x),
        Rotation::Cw90 => (px + pz + 1.0 - z, y, pz - px + x),
        Rotation::Cw180 => (px + px + 1.0 - x, y, pz + pz + 1.0 - z),
        Rotation::None => {
            if mirrored {
                (x, y, z)
            } else {
                p
            }
        }
    }
}

// Records the template entities inside the chunk box.
fn place_entities(
    level: &mut Level<'_, '_>,
    template: &Template,
    position: Pos,
    settings: &Settings,
    chunk_box: &BoundingBox,
) {
    for e in &template.entities {
        let bp = transform(
            e.block_pos,
            settings.mirror,
            settings.rotation,
            settings.pivot,
        );
        let bp = (bp.0 + position.0, bp.1 + position.1, bp.2 + position.2);
        if !chunk_box.is_inside(bp.0, bp.1, bp.2) {
            continue;
        }
        let v = transform_vec(e.pos, settings.mirror, settings.rotation, settings.pivot);
        let exact = [
            v.0 + f64::from(position.0),
            v.1 + f64::from(position.1),
            v.2 + f64::from(position.2),
        ];
        let at = exact.map(|c| c.floor() as i32);
        let id = e
            .nbt
            .get("id")
            .and_then(Tag::as_str)
            .unwrap_or("")
            .to_owned();
        let mut nbt = e.nbt.clone();
        nbt.shift_remove("UUID");
        nbt.insert("Pos".into(), Tag::List(exact.map(Tag::Double).to_vec()));
        if nbt.contains_key("block_pos") {
            nbt.insert("block_pos".into(), Tag::IntArray(vec![bp.0, bp.1, bp.2]));
        }
        if let Some(Tag::List(r)) = nbt.get_mut("Rotation")
            && let Some(Tag::Float(yaw)) = r.first_mut()
        {
            *yaw = turned(*yaw, settings.mirror, settings.rotation);
        }
        level.out.entities.push(EntitySpawn {
            id,
            pos: (at[0], at[1], at[2]),
            nbt: Some(nbt),
            fresh: settings.finalize_entities,
        });
    }
}

// Yaw of a template entity after the template was turned and mirrored.
fn turned(yaw: f32, mirror: Mirror, rotation: Rotation) -> f32 {
    let yaw = (yaw + 180.0).rem_euclid(360.0) - 180.0;
    let mirrored = match mirror {
        Mirror::None => yaw,
        Mirror::LeftRight => 180.0 - yaw,
        Mirror::FrontBack => -yaw,
    };
    let quarter = match rotation {
        Rotation::None => 0.0,
        Rotation::Cw90 => 90.0,
        Rotation::Cw180 => 180.0,
        Rotation::Ccw90 => 270.0,
    };
    mirrored + quarter
}

// Block entity types whose block entity holds a loot table.
fn is_randomizable(id: &str) -> bool {
    matches!(
        strip(id),
        "chest"
            | "trapped_chest"
            | "barrel"
            | "crafter"
            | "dispenser"
            | "dropper"
            | "hopper"
            | "shulker_box"
            | "decorated_pot"
    )
}

// Block entity type of blocks that get one without template data.
fn block_entity_type(state: u32) -> Option<&'static str> {
    match states::block_name(state) {
        "minecraft:suspicious_sand" | "minecraft:suspicious_gravel" => {
            Some("minecraft:brushable_block")
        }
        "minecraft:chest" => Some("minecraft:chest"),
        "minecraft:trapped_chest" => Some("minecraft:trapped_chest"),
        "minecraft:barrel" => Some("minecraft:barrel"),
        _ => None,
    }
}

/// Places a template into a chunk inside a box.
#[allow(clippy::too_many_arguments)]
pub fn place_template(
    level: &mut Level<'_, '_>,
    random: &mut impl RandomSource,
    template: &Template,
    position: Pos,
    reference: Pos,
    settings: &Settings,
    chunk_box: &BoundingBox,
) -> bool {
    if template.palettes.is_empty()
        || template.size.0 < 1
        || template.size.1 < 1
        || template.size.2 < 1
    {
        return false;
    }
    let blocks: &Vec<BlockInfo> = &template.palettes[template.palette_index(position)];
    let env = Env {
        reference,
        position,
    };
    let only_current = !settings
        .processors
        .iter()
        .any(|p| matches!(p, Processor::Capped(..)));
    let mut originals: Vec<Pb> = Vec::new();
    let mut processed: Vec<Pb> = Vec::new();
    for b in blocks {
        let p = transform(b.pos, settings.mirror, settings.rotation, settings.pivot);
        let world = (p.0 + position.0, p.1 + position.1, p.2 + position.2);
        if only_current && !chunk_box.is_inside(world.0, world.1, world.2) {
            continue;
        }
        let mut cur = Some(Pb {
            pos: world,
            state: b.state,
            nbt: b.nbt.clone(),
            local: b.pos,
        });
        for proc in &settings.processors {
            let Some(c) = cur else { break };
            cur = apply(proc, c, level, &env);
        }
        if let Some(c) = cur {
            originals.push(Pb {
                pos: world,
                state: b.state,
                nbt: None,
                local: b.pos,
            });
            processed.push(c);
        }
    }
    finalize_capped(
        &settings.processors,
        &originals,
        &mut processed,
        level,
        &env,
    );
    let mut locked: Vec<Pos> = Vec::new();
    let mut to_fill: Vec<Pos> = Vec::new();
    let mut placed_at: Vec<[i32; 3]> = Vec::new();
    for b in &processed {
        if !chunk_box.is_inside(b.pos.0, b.pos.1, b.pos.2) {
            continue;
        }
        let prev = fluid_of(level.get(b.pos.0, b.pos.1, b.pos.2)).filter(|f| f.source);
        let mut state = states::rotate(states::mirror(b.state, settings.mirror), settings.rotation);
        let holds_source = fluid_of(state).is_some_and(|f| f.source);
        let takes_water = settings.waterlogging && !holds_source && may_hold_water(state);
        let filled = takes_water && prev.is_some_and(|f| f.is_water());
        if filled {
            state = states::set(state, "waterlogged", "true");
        }
        // Jigsaw pieces place with the known shape flag.
        let ok = if settings.known_shape {
            level.set_known_shape(b.pos.0, b.pos.1, b.pos.2, state)
        } else {
            level.set(b.pos.0, b.pos.1, b.pos.2, state)
        };
        if !ok {
            continue;
        }
        placed_at.push([b.pos.0, b.pos.1, b.pos.2]);
        if settings.waterlogging && holds_source {
            locked.push(b.pos);
        }
        if takes_water && prev.is_none() {
            to_fill.push(b.pos);
        }
        if let Some(nbt) = &b.nbt
            && magnetite_data::block_data::block_entity(state).is_some()
            && let Some(id) = nbt
                .get("id")
                .and_then(Tag::as_str)
                .or_else(|| block_entity_type(state))
        {
            let mut data = (**nbt).clone();
            data.insert("id".into(), Tag::String(id.to_owned()));
            if is_randomizable(id) {
                data.insert("LootTableSeed".into(), Tag::Long(random.next_long()));
            }
            data.insert("x".into(), Tag::Int(b.pos.0));
            data.insert("y".into(), Tag::Int(b.pos.1));
            data.insert("z".into(), Tag::Int(b.pos.2));
            level.out.put_block_entity(BlockEntity {
                pos: b.pos,
                id: id.to_owned(),
                nbt: data,
            });
        }
        if filled {
            level.schedule_fluid(b.pos.0, b.pos.1, b.pos.2);
        }
    }
    let dirs = [(0, 1, 0), (0, 0, -1), (1, 0, 0), (0, 0, 1), (-1, 0, 0)];
    let mut filled = true;
    while filled && !to_fill.is_empty() {
        filled = false;
        to_fill.retain(|p| {
            let source = |q: Pos| fluid_of(level.get(q.0, q.1, q.2)).filter(|f| f.source);
            let found = source(*p).or_else(|| {
                dirs.iter()
                    .map(|d| (p.0 + d.0, p.1 + d.1, p.2 + d.2))
                    .filter(|n| !locked.contains(n))
                    .find_map(source)
            });
            let Some(fluid) = found else {
                return true;
            };
            let here = level.get(p.0, p.1, p.2);
            if fluid.is_water() && may_hold_water(here) {
                level.update_state(p.0, p.1, p.2, states::set(here, "waterlogged", "true"));
                level.schedule_fluid(p.0, p.1, p.2);
            }
            filled = true;
            false
        });
    }
    if !settings.known_shape
        && let Some(mut cells) = Cells::around(placed_at.iter().copied())
    {
        for at in &placed_at {
            cells.fill(*at);
        }
        update_edges(level, &cells);
        for at in placed_at {
            update_from_neighbours(level, at);
        }
    }
    if !settings.ignore_entities {
        place_entities(level, template, position, settings, chunk_box);
    }
    true
}

pub(super) fn ignore_list(i: Ignore) -> Vec<String> {
    match i {
        Ignore::StructureBlock => vec!["minecraft:structure_block".into()],
        Ignore::StructureAndAir => vec!["minecraft:air".into(), "minecraft:structure_block".into()],
    }
}

fn place_single(
    level: &mut Level<'_, '_>,
    random: &mut WorldgenRandom,
    el: &SingleElement,
    pp: &PoolPiece,
    reference: Pos,
    chunk_box: &BoundingBox,
) {
    let Some(template) = Template::load(&el.location) else {
        return;
    };
    // Legacy elements drop air after all other processors.
    let mut procs = Vec::new();
    if !el.legacy {
        procs.push(Processor::BlockIgnore(ignore_list(Ignore::StructureBlock)));
    }
    if !level.keep_jigsaws {
        procs.push(Processor::JigsawReplacement);
    }
    procs.extend(load_processors(&el.processors));
    if el.projection == Projection::TerrainMatching {
        procs.push(Processor::Gravity(-1));
    }
    if el.legacy {
        procs.push(Processor::BlockIgnore(ignore_list(Ignore::StructureAndAir)));
    }
    let settings = Settings {
        rotation: pp.rotation,
        mirror: Mirror::None,
        pivot: (0, 0, 0),
        processors: procs,
        waterlogging: el.liquid.unwrap_or(pp.apply_waterlogging),
        known_shape: true,
        ignore_entities: false,
        finalize_entities: true,
    };
    place_template(
        level,
        random,
        &template,
        pp.position,
        reference,
        &settings,
        chunk_box,
    );
}

fn place_element(
    level: &mut Level<'_, '_>,
    random: &mut WorldgenRandom,
    el: &Element,
    pp: &PoolPiece,
    reference: Pos,
    chunk_box: &BoundingBox,
) {
    match el {
        Element::Single(s) => place_single(level, random, s, pp, reference, chunk_box),
        Element::List(els, _) => {
            for e in els {
                place_element(level, random, e, pp, reference, chunk_box);
            }
        }
        Element::Feature(name, _) => {
            if let Some(f) = level.features {
                f.run(level, random, name, pp.position);
            }
        }
        Element::Empty => {}
    }
}

/// Places one piece into a level.
pub fn place_piece(
    level: &mut Level<'_, '_>,
    random: &mut WorldgenRandom,
    piece: &Piece,
    reference: Pos,
    chunk_box: &BoundingBox,
) -> bool {
    match &piece.data {
        PieceData::Pool(pp) => {
            place_element(level, random, &pp.element, pp, reference, chunk_box);
            true
        }
        PieceData::Template(tp) => {
            super::special::place_template_piece(level, random, tp, reference, chunk_box);
            true
        }
        PieceData::Custom(c) => {
            c.place(piece, level, random, chunk_box, reference);
            true
        }
        _ => false,
    }
}

impl StructureGenerator<'_> {
    /// Box of a chunk that structures may write to.
    pub fn writable_box(&self, pos: magnetite_world::ChunkPos) -> BoundingBox {
        let g = self.generator();
        BoundingBox::new(
            pos.x * 16,
            g.min_y() + 1,
            pos.z * 16,
            pos.x * 16 + 15,
            g.min_y() + g.height() - 1,
            pos.z * 16 + 15,
        )
    }

    /// Places the pieces of one start that reach the chunk.
    pub fn place_start(
        &self,
        start: &StructureStart,
        chunk: &mut Chunk,
        heights: &dyn HeightProvider,
        random: &mut WorldgenRandom,
        out: &mut Placed,
    ) -> usize {
        self.place_start_with(start, chunk, heights, random, out, None)
    }

    /// Places a start with a runner for jigsaw feature elements.
    pub fn place_start_with(
        &self,
        start: &StructureStart,
        chunk: &mut Chunk,
        heights: &dyn HeightProvider,
        random: &mut WorldgenRandom,
        out: &mut Placed,
        features: Option<&dyn FeatureRunner>,
    ) -> usize {
        let chunk_box = self.writable_box(chunk.pos);
        let Some(first) = start.pieces.first() else {
            return 0;
        };
        let c = first.bbox.center();
        let reference = (c.0, first.bbox.min_y, c.2);
        let mut level = Level::new(self, chunk, heights, out);
        level.features = features;
        let mut n = 0;
        for p in &start.pieces {
            if p.bbox.intersects(&chunk_box)
                && place_piece(&mut level, random, p, reference, &chunk_box)
            {
                n += 1;
            }
        }
        if first.kind == "wmp" {
            super::legacy::mansion::after_place(&mut level, &start.pieces, &chunk_box);
        }
        n
    }

    /// Places a start and lets plugins change what it places.
    pub fn place_start_told(
        &self,
        start: &StructureStart,
        chunk: &mut Chunk,
        heights: &dyn HeightProvider,
        random: &mut WorldgenRandom,
        out: &mut Placed,
        by: PlacedBy<'_>,
    ) -> usize {
        let (features, command) = match by {
            PlacedBy::World(features) => (features, false),
            PlacedBy::Command => (None, true),
        };
        let g = self.generator();
        let asked = g
            .structure_events()
            .and_then(|e| Some((e, e.places(start, chunk.pos, command)?)));
        let Some((events, token)) = asked else {
            return self.place_start_with(start, chunk, heights, random, out, features);
        };
        let placement = Placement::begin(chunk, g.min_y(), g.height());
        let entities = out.entities.len();
        let n = self.place_start_with(start, chunk, heights, random, out, features);
        placement.finish(events, token, chunk, out, entities);
        n
    }

    /// Places every supported piece of a start into a chunk with default heights and random.
    pub fn place_in_chunk(&self, start: &StructureStart, chunk: &mut Chunk) -> usize {
        let mut random = WorldgenRandom::new(Random::new(false, 0));
        let mut out = Placed::default();
        self.place_start(start, chunk, self, &mut random, &mut out)
    }

    /// Places all starts of one structure that reach the chunk.
    pub fn place_structure(
        &self,
        structure: usize,
        chunk: &mut Chunk,
        heights: &dyn HeightProvider,
        out: &mut Placed,
    ) -> usize {
        self.place_structure_with(structure, chunk, heights, out, None)
    }

    /// Places a structure with a runner for jigsaw feature elements.
    pub fn place_structure_with(
        &self,
        structure: usize,
        chunk: &mut Chunk,
        heights: &dyn HeightProvider,
        out: &mut Placed,
        features: Option<&dyn FeatureRunner>,
    ) -> usize {
        let defs = self.defs();
        let step = defs.step_ordinal(&defs.structures[structure].step);
        let index = defs.index_in_step(structure);
        let mut random = WorldgenRandom::new(Random::new(false, 0));
        let deco = random.set_decoration_seed(self.seed(), chunk.pos.x * 16, chunk.pos.z * 16);
        random.set_feature_seed(deco, index, step);
        let mut n = 0;
        for s in self.starts_reaching(chunk.pos) {
            if s.index == structure {
                let by = PlacedBy::World(features);
                n += self.place_start_told(&s, chunk, heights, &mut random, out, by);
            }
        }
        n
    }
}
