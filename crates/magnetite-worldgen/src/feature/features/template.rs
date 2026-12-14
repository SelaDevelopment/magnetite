// Template based features, fossils and template placements such as the desert well.

use super::{Feature, Pos, Region};
use crate::feature::block_states::{self, ids};
use crate::feature::provider::{jint, jstr};
use crate::feature::region::Hm;
use crate::generator::WorldGenerator;
use crate::random::{RandomSource, WorldgenRandom};
use crate::structure::StructureGenerator;
use crate::structure::geom::{BoundingBox, Mirror, Rotation, transform};
use crate::structure::level::{ChunkHeights, HeightProvider, Level, Placed};
use crate::structure::place::{Processor, Settings, load_processors, place_template};
use crate::structure::states::rotate;
use crate::structure::template::Template;
use magnetite_world::{Chunk, ChunkPos};
use serde_json::Value;
use std::cell::Cell;
use std::sync::Arc;

type Rng = WorldgenRandom;

thread_local! {
    static CURRENT: Cell<*const WorldGenerator> = const { Cell::new(std::ptr::null()) };
}

/// Marks the generator used by template features on this thread while alive.
pub struct GeneratorScope;

impl GeneratorScope {
    /// Enters the scope for a generator.
    pub fn enter(g: &WorldGenerator) -> GeneratorScope {
        CURRENT.with(|c| c.set(g as *const WorldGenerator));
        GeneratorScope
    }
}

impl Drop for GeneratorScope {
    fn drop(&mut self) {
        CURRENT.with(|c| c.set(std::ptr::null()));
    }
}

struct RegionView<'a> {
    r: &'a Region,
}

impl HeightProvider for RegionView<'_> {
    fn heights(&self, chunk: ChunkPos) -> Arc<ChunkHeights> {
        let (bx, bz) = (chunk.x * 16, chunk.z * 16);
        let mut ws = Vec::with_capacity(256);
        let mut of = Vec::with_capacity(256);
        for z in 0..16 {
            for x in 0..16 {
                ws.push(self.r.height_at(Hm::WorldSurfaceWg, bx + x, bz + z));
                of.push(self.r.height_at(Hm::OceanFloorWg, bx + x, bz + z));
            }
        }
        Arc::new(ChunkHeights {
            world_surface_wg: ws,
            ocean_floor_wg: of,
        })
    }

    fn block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        self.r.get(super::Pos { x, y, z })
    }
}

// Runs the structure template placement against the region.
fn place_in_region(
    r: &mut Region,
    rng: &mut Rng,
    tpl: &Template,
    pos: Pos,
    settings: &Settings,
    bbox: &BoundingBox,
) -> bool {
    let gp = CURRENT.with(Cell::get);
    if gp.is_null() {
        return false;
    }
    // SAFETY the pointer is set by the decorate call that owns this thread and outlives it.
    let gen_ref: &WorldGenerator = unsafe { &*gp };
    let sg = StructureGenerator::new(gen_ref);
    let (cx, cz) = (r.cx, r.cz);
    let mut chunk = Chunk::with_height(ChunkPos::new(cx, cz), 0, r.min_y, r.height);
    let air = ids().air.def;
    for y in r.min_y..r.min_y + r.height {
        for z in 0..16 {
            for x in 0..16 {
                let s = r.get(Pos {
                    x: cx * 16 + x,
                    y,
                    z: cz * 16 + z,
                });
                if s != air {
                    chunk.set_block(x as usize, y, z as usize, s);
                }
            }
        }
    }
    let mut placed = Placed::default();
    let ok = {
        let view = RegionView { r };
        let mut level = Level::new(&sg, &mut chunk, &view, &mut placed);
        place_template(
            &mut level,
            rng,
            tpl,
            (pos.x, pos.y, pos.z),
            (pos.x, pos.y, pos.z),
            settings,
            bbox,
        )
    };
    for y in r.min_y..r.min_y + r.height {
        for z in 0..16 {
            for x in 0..16 {
                let (xu, zu) = (x as usize, z as usize);
                let s = chunk.block(xu, y, zu);
                let q = Pos {
                    x: cx * 16 + x,
                    y,
                    z: cz * 16 + z,
                };
                if s != r.get(q) {
                    r.set_known_shape(q, s);
                }
            }
        }
    }
    for ((x, y, z), s) in placed.spill {
        r.set_known_shape(Pos { x, y, z }, s);
    }
    // The template level marked what its writes ask for, in write order.
    for (x, y, z) in placed.post {
        r.mark(Pos { x, y, z });
    }
    for tick in placed.ticks {
        r.schedule(tick);
    }
    r.block_entities.append(&mut placed.block_entities);
    r.entities.append(&mut placed.entities);
    ok
}

fn rotation_of(i: i32) -> Rotation {
    match i {
        0 => Rotation::None,
        1 => Rotation::Cw90,
        2 => Rotation::Cw180,
        _ => Rotation::Ccw90,
    }
}

fn load(name: &str) -> Option<Arc<Template>> {
    Template::load(name.strip_prefix("minecraft:").unwrap_or(name))
}

fn settings(rotation: Rotation, processors: Vec<Processor>) -> Settings {
    Settings {
        rotation,
        mirror: Mirror::None,
        pivot: (0, 0, 0),
        processors,
        waterlogging: true,
        known_shape: false,
        ignore_entities: false,
        finalize_entities: false,
    }
}

fn whole_region(r: &Region) -> BoundingBox {
    BoundingBox::new(
        (r.cx - 1) * 16,
        r.min_y,
        (r.cz - 1) * 16,
        (r.cx + 2) * 16 - 1,
        r.min_y + r.height - 1,
        (r.cz + 2) * 16 - 1,
    )
}

// One draw for the palette pick of a placement, only single palettes occur in the data.
fn palette_draw(rng: &mut Rng, tpl: &Template) {
    rng.next_int_bound(tpl.palettes.len().max(1) as i32);
}

struct Fossil {
    fossils: Vec<String>,
    overlays: Vec<String>,
    fossil_processors: Value,
    overlay_processors: Value,
    max_empty: i32,
}

/// Parses the fossil feature.
pub fn parse_fossil(v: &Value) -> Arc<dyn Feature> {
    let list = |k: &str| -> Vec<String> {
        v[k].as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    Arc::new(Fossil {
        fossils: list("fossil_structures"),
        overlays: list("overlay_structures"),
        fossil_processors: v["fossil_processors"].clone(),
        overlay_processors: v["overlay_processors"].clone(),
        max_empty: jint(v, "max_empty_corners_allowed", 0),
    })
}

impl Feature for Fossil {
    fn place(&self, r: &mut Region, rng: &mut Rng, origin: Pos) -> bool {
        let rotation = rotation_of(rng.next_int_bound(4));
        let index = rng.next_int_bound(self.fossils.len() as i32) as usize;
        let (Some(base), Some(overlay)) = (load(&self.fossils[index]), load(&self.overlays[index]))
        else {
            return false;
        };
        let (cx, cz) = (origin.chunk_x(), origin.chunk_z());
        let bbox = BoundingBox::new(
            cx * 16 - 16,
            r.min_y,
            cz * 16 - 16,
            cx * 16 + 15 + 16,
            r.min_y + r.height - 1,
            cz * 16 + 15 + 16,
        );
        let size = base.size_rot(rotation);
        let low = origin.off(-size.0 / 2, 0, -size.2 / 2);
        let mut lowest = origin.y;
        for xs in 0..size.0 {
            for zs in 0..size.2 {
                lowest = lowest.min(r.height_at(Hm::OceanFloorWg, low.x + xs, low.z + zs));
            }
        }
        let target_y = (lowest - 15 - rng.next_int_bound(10)).max(r.min_y + 10);
        let zero = zero_position(
            Pos {
                x: low.x,
                y: target_y,
                z: low.z,
            },
            rotation,
            base.size.0,
            base.size.2,
        );
        let tb = base.bounding_box((zero.x, zero.y, zero.z), rotation, (0, 0, 0), Mirror::None);
        let mut empty = 0;
        for x in [tb.min_x, tb.max_x] {
            for y in [tb.min_y, tb.max_y] {
                for z in [tb.min_z, tb.max_z] {
                    let s = r.get(Pos { x, y, z });
                    if block_states::is_air(s) || ids().lava.is(s) || ids().water.is(s) {
                        empty += 1;
                    }
                }
            }
        }
        if empty > self.max_empty {
            return false;
        }
        palette_draw(rng, &base);
        place_fossil(
            r,
            rng,
            &base,
            zero,
            rotation,
            &self.fossil_processors,
            &bbox,
        );
        palette_draw(rng, &overlay);
        place_fossil(
            r,
            rng,
            &overlay,
            zero,
            rotation,
            &self.overlay_processors,
            &bbox,
        );
        true
    }
}

// Places a fossil template with the shared random drawing the block rot.
fn place_fossil(
    r: &mut Region,
    rng: &mut Rng,
    tpl: &Template,
    pos: Pos,
    rot: Rotation,
    procs: &Value,
    bbox: &BoundingBox,
) {
    let list = match procs {
        Value::String(n) => magnetite_data::files::data_json(&format!(
            "worldgen/processor_list/{}.json",
            n.strip_prefix("minecraft:").unwrap_or(n)
        )),
        other => Some(other.clone()),
    };
    let entries: Vec<Value> = list
        .and_then(|l| l["processors"].as_array().cloned())
        .unwrap_or_default();
    let mut integrity: Option<f32> = None;
    let mut protected: Option<Arc<Vec<bool>>> = None;
    let mut rules: Vec<(u32, u32)> = Vec::new();
    for e in &entries {
        match jstr(e, "processor_type")
            .strip_prefix("minecraft:")
            .unwrap_or("")
        {
            "block_rot" => integrity = Some(e["integrity"].as_f64().unwrap_or(1.0) as f32),
            "protected_blocks" => {
                protected = Some(crate::feature::provider::block_set(&e["value"]))
            }
            "rule" => {
                for rule in e["rules"].as_array().into_iter().flatten() {
                    let input = block_states::default_of(jstr(&rule["input_predicate"], "block"));
                    let output = block_states::state_from_json(&rule["output_state"]);
                    rules.push((input, output));
                }
            }
            _ => {}
        }
    }
    let Some(palette) = tpl.palettes.first() else {
        return;
    };
    let mut writes: Vec<(Pos, u32)> = Vec::new();
    for b in palette {
        let drop = match integrity {
            Some(i) => !(rng.next_float() <= i),
            None => false,
        };
        if drop {
            continue;
        }
        let (px, py, pz) = transform(b.pos, Mirror::None, rot, (0, 0, 0));
        let w = Pos {
            x: px + pos.x,
            y: py + pos.y,
            z: pz + pos.z,
        };
        if protected.as_ref().is_some_and(|p| p[r.get(w) as usize]) {
            continue;
        }
        let mut state = b.state;
        for (input, output) in &rules {
            if block_states::info(state).name == block_states::info(*input).name {
                state = *output;
                break;
            }
        }
        writes.push((w, rotate(state, rot)));
    }
    for (w, s) in writes {
        if bbox.is_inside(w.x, w.y, w.z) {
            r.set(w, s);
        }
    }
}

fn zero_position(zero: Pos, rotation: Rotation, size_x: i32, size_z: i32) -> Pos {
    let (sx, sz) = (size_x - 1, size_z - 1);
    match rotation {
        Rotation::Ccw90 => zero.off(0, 0, sx),
        Rotation::Cw90 => zero.off(sz, 0, 0),
        Rotation::Cw180 => zero.off(sx, 0, sz),
        Rotation::None => zero,
    }
}

struct Entry {
    id: String,
    weight: i32,
    rotations: Vec<i32>,
}

struct TemplateFeature {
    entries: Vec<Entry>,
    processors: Option<Value>,
}

/// Parses the template feature.
pub fn parse_template(v: &Value) -> Arc<dyn Feature> {
    let entries = v["templates"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|e| Entry {
                    id: jstr(&e["data"], "id").to_owned(),
                    weight: jint(e, "weight", 1),
                    rotations: match e["data"].get("rotations").and_then(Value::as_array) {
                        Some(l) => l
                            .iter()
                            .map(|x| match x.as_str().unwrap_or("none") {
                                "clockwise_90" => 1,
                                "180" | "clockwise_180" => 2,
                                "counterclockwise_90" => 3,
                                _ => 0,
                            })
                            .collect(),
                        None => vec![0, 1, 2, 3],
                    },
                })
                .collect()
        })
        .unwrap_or_default();
    Arc::new(TemplateFeature {
        entries,
        processors: v.get("processors").cloned(),
    })
}

impl Feature for TemplateFeature {
    fn place(&self, r: &mut Region, rng: &mut Rng, origin: Pos) -> bool {
        let weights: Vec<i32> = self.entries.iter().map(|e| e.weight).collect();
        let entry = &self.entries[block_states::pick_weighted(&weights, rng)];
        let rot =
            rotation_of(entry.rotations[rng.next_int_bound(entry.rotations.len() as i32) as usize]);
        let Some(tpl) = load(&entry.id) else {
            return false;
        };
        let off = |axis_x: bool| -> (i32, i32) {
            // The negative direction of the axis rotated, scaled by half the size.
            let (dx, dz) = if axis_x { (-1, 0) } else { (0, -1) };
            let (rx, rz) = match rot {
                Rotation::None => (dx, dz),
                Rotation::Cw90 => (-dz, dx),
                Rotation::Cw180 => (-dx, -dz),
                Rotation::Ccw90 => (dz, -dx),
            };
            let half = (if axis_x { tpl.size.0 } else { tpl.size.2 }) / 2;
            (rx * half, rz * half)
        };
        let (ax, az) = off(true);
        let (bx, bz) = off(false);
        let pos = origin.off(ax + bx, 0, az + bz);
        palette_draw(rng, &tpl);
        let procs = self
            .processors
            .as_ref()
            .map(load_processors)
            .unwrap_or_default();
        let st = settings(rot, procs);
        let bbox = whole_region(r);
        place_in_region(r, rng, &tpl, pos, &st, &bbox)
    }
}
