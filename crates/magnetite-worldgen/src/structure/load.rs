// Reads saved structure starts and pieces back, the reverse of the save module.

use super::defs::norm;
use super::geom::{BoundingBox, Direction, Mirror, Pos, Rotation};
use super::jigsaw::{Junction, PoolPiece, Projection, parse_element};
use super::legacy::fortress_place::Fort;
use super::legacy::mineshaft_place::Mineshaft;
use super::legacy::template_piece::{Ignore, Special, TemplatePiece};
use super::legacy::{monument, scattered, scattered_place, stronghold};
use super::template::Template;
use super::{Piece, PieceData, StructureGenerator, StructureStart, defs, new_chunk_random};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::ChunkPos;
use serde_json::Value;
use std::sync::{Arc, Mutex};

pub(super) fn int(tag: &Compound, key: &str) -> i32 {
    tag.get(key).and_then(Tag::as_i64).unwrap_or(0) as i32
}

pub(super) fn flag(tag: &Compound, key: &str) -> bool {
    tag.get(key).and_then(Tag::as_i64).unwrap_or(0) != 0
}

fn float(tag: &Compound, key: &str) -> f32 {
    match tag.get(key) {
        Some(Tag::Float(v)) => *v,
        Some(Tag::Double(v)) => *v as f32,
        Some(t) => t.as_i64().unwrap_or(0) as f32,
        None => 0.0,
    }
}

fn text<'a>(tag: &'a Compound, key: &str) -> Option<&'a str> {
    tag.get(key).and_then(Tag::as_str)
}

fn ints(tag: &Tag) -> Vec<i32> {
    match tag {
        Tag::IntArray(v) => v.clone(),
        Tag::List(l) => l.iter().filter_map(Tag::as_i64).map(|v| v as i32).collect(),
        _ => Vec::new(),
    }
}

pub(super) fn box_of(tag: &Tag) -> Option<BoundingBox> {
    let [x0, y0, z0, x1, y1, z1] = ints(tag)[..] else {
        return None;
    };
    Some(BoundingBox::new(x0, y0, z0, x1, y1, z1))
}

fn rotation(tag: &Compound, key: &str) -> Option<Rotation> {
    Rotation::from_name(&text(tag, key)?.to_ascii_lowercase())
}

fn mirror(tag: &Compound, key: &str) -> Option<Mirror> {
    match text(tag, key)?.to_ascii_lowercase().as_str() {
        "none" => Some(Mirror::None),
        "left_right" => Some(Mirror::LeftRight),
        "front_back" => Some(Mirror::FrontBack),
        _ => None,
    }
}

// Direction of a saved horizontal data value, none for minus one.
fn direction(v: i32) -> Option<Direction> {
    Some(match v {
        -1 => return None,
        v => match v & 3 {
            0 => Direction::South,
            1 => Direction::West,
            2 => Direction::North,
            _ => Direction::East,
        },
    })
}

// Saved data such as a pool element as JSON, the form the pool parser reads.
fn json(t: &Tag) -> Value {
    match t {
        Tag::String(s) => Value::String(s.clone()),
        Tag::Byte(v) => Value::from(*v),
        Tag::Float(v) => Value::from(*v as f64),
        Tag::Double(v) => Value::from(*v),
        Tag::List(l) => Value::Array(l.iter().map(json).collect()),
        Tag::Compound(c) => {
            Value::Object(c.iter().map(|(k, v)| (k.to_string(), json(v))).collect())
        }
        t => t.as_i64().map_or(Value::Null, Value::from),
    }
}

fn pool_piece(tag: &Compound) -> Option<(BoundingBox, PieceData)> {
    let element = Arc::new(parse_element(&json(tag.get("pool_element")?), None)?);
    let position = (int(tag, "PosX"), int(tag, "PosY"), int(tag, "PosZ"));
    let rotation = rotation(tag, "rotation")?;
    let junctions = match tag.get("junctions") {
        Some(Tag::List(l)) => l
            .iter()
            .filter_map(Tag::as_compound)
            .map(|j| Junction {
                source_x: int(j, "source_x"),
                source_ground_y: int(j, "source_ground_y"),
                source_z: int(j, "source_z"),
                delta_y: int(j, "delta_y"),
                dest: if text(j, "dest_proj") == Some("terrain_matching") {
                    Projection::TerrainMatching
                } else {
                    Projection::Rigid
                },
            })
            .collect(),
        _ => Vec::new(),
    };
    let bbox = element.bounding_box(position, rotation);
    let data = PieceData::Pool(Arc::new(PoolPiece {
        element,
        position,
        ground_level_delta: int(tag, "ground_level_delta"),
        rotation,
        junctions,
        apply_waterlogging: text(tag, "liquid_settings") != Some("ignore_waterlogging"),
    }));
    Some((bbox, data))
}

fn portal(tag: &Compound, t: &mut TemplatePiece) -> Option<()> {
    if let Some(p) = tag.get("Pos").map(ints).filter(|p| p.len() == 3) {
        t.pos = (p[0], p[1], p[2]);
    }
    t.mirror = mirror(tag, "Mirror")?;
    let size = Template::load(&t.template)?.size;
    t.pivot = (size.0 / 2, 0, size.2 / 2);
    let props = tag.get("Properties")?.as_compound()?;
    t.special = Special::Portal {
        placement: text(tag, "VerticalPlacement")?.to_owned(),
        cold: flag(props, "cold"),
        mossiness: float(props, "mossiness"),
        air_pocket: flag(props, "air_pocket"),
        overgrown: flag(props, "overgrown"),
        vines: flag(props, "vines"),
        blackstone: flag(props, "replace_with_blackstone"),
    };
    Some(())
}

fn template_piece(kind: &str, tag: &Compound) -> Option<TemplatePiece> {
    let name = text(tag, "Template")?;
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    // These two save only the last part of their template name.
    let folder = match kind {
        "ecp" => "end_city/",
        "wmp" => "woodland_mansion/",
        _ => "",
    };
    let name = if name.starts_with(folder) {
        name.to_owned()
    } else {
        format!("{folder}{name}")
    };
    let rot = rotation(tag, if kind == "rupo" { "Rotation" } else { "Rot" })?;
    let pos: Pos = (int(tag, "TPX"), int(tag, "TPY"), int(tag, "TPZ"));
    let mut t = TemplatePiece::new(&name, pos, rot);
    match kind {
        "iglu" => scattered::igloo_settings(&mut t),
        "nefos" => t.special = Special::NetherFossil,
        "orp" => {
            t.integrity = Some(float(tag, "Integrity"));
            t.special = Special::OceanRuin {
                warm: text(tag, "BiomeType")?.eq_ignore_ascii_case("warm"),
                large: flag(tag, "IsLarge"),
            };
        }
        "shipwreck" => {
            t.pivot = (4, 0, 15);
            t.special = Special::Shipwreck {
                beached: flag(tag, "isBeached"),
            };
            if flag(tag, "height_adjusted") {
                t.adjusted = Arc::new(Mutex::new(Some(pos.1)));
            }
        }
        "ecp" => {
            let overwrite = flag(tag, "OW");
            if overwrite {
                t.ignore = Ignore::StructureBlock;
            }
            t.special = Special::EndCity(overwrite);
        }
        "wmp" => {
            t.mirror = mirror(tag, "Mi")?;
            t.ignore = Ignore::StructureBlock;
            t.special = Special::Mansion;
        }
        _ => portal(tag, &mut t)?,
    }
    Some(t)
}

/// Reads one saved piece, none for an unknown or broken one.
pub fn piece_from_nbt(tag: &Compound) -> Option<Piece> {
    let id = text(tag, "id")?.to_ascii_lowercase();
    let id = id.strip_prefix("minecraft:").unwrap_or(&id);
    // Names of older versions for jigsaw pieces.
    let id = match id {
        "nvi" | "pcp" | "bastionremnant" | "runtime" => "jigsaw",
        id => id,
    };
    let kind = *KINDS.iter().find(|k| **k == id)?;
    let mut p = Piece::new(kind, box_of(tag.get("BB")?)?);
    p.gen_depth = int(tag, "GD");
    p.orientation = direction(int(tag, "O"));
    p.data = match kind {
        "jigsaw" => {
            let (bbox, data) = pool_piece(tag)?;
            p.bbox = bbox;
            data
        }
        "iglu" | "nefos" | "orp" | "shipwreck" | "ecp" | "wmp" | "rupo" => {
            let t = template_piece(kind, tag)?;
            p.orientation = Some(Direction::North);
            p.bbox = t.bounding_box();
            PieceData::Template(Arc::new(t))
        }
        "msroom" | "mscorridor" | "mscrossing" | "msstairs" => {
            PieceData::Custom(Arc::new(Mineshaft::load(kind, tag)))
        }
        "tedp" | "tejp" | "tesh" | "btp" => scattered_place::load(kind, p.bbox, tag),
        // The monument builds its rooms again from the start chunk.
        "omb" => PieceData::None,
        k if k.starts_with("sh") => stronghold::load(k, tag)?,
        _ => PieceData::Custom(Arc::new(Fort::load(tag))),
    };
    Some(p)
}

// Every saved piece type id.
const KINDS: [&str; 44] = [
    "jigsaw",
    "iglu",
    "nefos",
    "orp",
    "shipwreck",
    "ecp",
    "wmp",
    "rupo",
    "msroom",
    "mscorridor",
    "mscrossing",
    "msstairs",
    "tedp",
    "tejp",
    "tesh",
    "btp",
    "omb",
    "shstart",
    "shs",
    "shph",
    "shlt",
    "shrt",
    "shrc",
    "shssd",
    "shsd",
    "sh5c",
    "shcc",
    "shli",
    "shpr",
    "shfc",
    "nebs",
    "nebcr",
    "nerc",
    "nesr",
    "nemt",
    "nece",
    "nesc",
    "nescsc",
    "nescrt",
    "nesclt",
    "neccs",
    "nectb",
    "necsr",
    "nebef",
];

/// Reads a saved structure start, none for an unknown structure or one without pieces.
pub fn start_from_nbt(
    sg: &StructureGenerator<'_>,
    key: &str,
    tag: &Compound,
) -> Option<StructureStart> {
    let id = norm(key);
    let index = sg
        .defs()
        .structures
        .iter()
        .position(|d| norm(&d.id) == id)?;
    let def = &sg.defs().structures[index];
    let Some(Tag::List(children)) = tag.get("Children") else {
        return None;
    };
    let chunk = ChunkPos::new(int(tag, "ChunkX"), int(tag, "ChunkZ"));
    let mut pieces: Vec<Piece> = children
        .iter()
        .filter_map(Tag::as_compound)
        .filter_map(piece_from_nbt)
        .collect();
    let first = pieces.first()?;
    if first.kind == "omb" {
        let mut random = new_chunk_random(sg.seed(), chunk.x, chunk.z);
        let b = first.bbox;
        pieces = vec![monument::building(
            &mut random,
            b.min_x,
            b.min_z,
            first.orientation,
        )];
    }
    let mut bbox = pieces[0].bbox;
    for p in &pieces {
        bbox.encapsulate(&p.bbox);
    }
    if def.adaptation != defs::Adaptation::None {
        bbox = bbox.inflated_by(12);
    }
    Some(StructureStart {
        structure: def.id.clone(),
        index,
        chunk,
        pieces,
        bbox,
    })
}

/// Reads the starts of the saved structure data of a chunk, without the broken ones like vanilla.
pub fn starts_from_nbt(sg: &StructureGenerator<'_>, structures: &Compound) -> Vec<StructureStart> {
    let Some(starts) = structures.get("starts").and_then(Tag::as_compound) else {
        return Vec::new();
    };
    starts
        .iter()
        .filter_map(|(k, t)| start_from_nbt(sg, k, t.as_compound()?))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::SavedStarts;
    use super::super::save::start_to_nbt;
    use super::*;
    use crate::{Dimension, WorldGenerator};
    use std::collections::HashSet;

    // Everything of a piece the placement reads.
    fn describe(p: &Piece) -> String {
        let data = match &p.data {
            PieceData::Pool(v) => format!("{v:?}"),
            PieceData::Template(v) => format!("{v:?}"),
            PieceData::Custom(v) => format!("{v:?}"),
            other => format!("{other:?}"),
        };
        format!("{} {:?} {:?} {data}", p.kind, p.bbox, p.orientation)
    }

    fn chunk_of(start: &StructureStart) -> Compound {
        let mut starts = Compound::new();
        starts.insert(
            norm(&start.structure),
            Tag::Compound(start_to_nbt(start, 0).expect("every piece saves")),
        );
        let mut c = Compound::new();
        c.insert("starts".into(), Tag::Compound(starts));
        c
    }

    #[test]
    fn saved_starts_load_as_they_were() {
        let mut kinds = HashSet::new();
        let mut names = HashSet::new();
        for dim in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
            let g = WorldGenerator::new(dim, 12345).unwrap();
            let sg = StructureGenerator::new(&g);
            for index in 0..sg.defs().structures.len() {
                for i in 0..6 {
                    // Without the biome check so every structure turns up near the origin.
                    let Some(mut start) = sg.generate_start_in(index, i * 7 - 11, 5 - i * 3, false)
                    else {
                        continue;
                    };
                    // A jigsaw piece loses the room it made for tall children, like in vanilla.
                    for p in &mut start.pieces {
                        if let PieceData::Pool(v) = &p.data {
                            p.bbox = v.element.bounding_box(v.position, v.rotation);
                        }
                    }
                    names.insert(start.structure.clone());
                    let back = starts_from_nbt(&sg, &chunk_of(&start));
                    assert_eq!(back.len(), 1, "{}", start.structure);
                    let back = &back[0];
                    assert_eq!(back.index, index);
                    assert_eq!(back.chunk, start.chunk);
                    let b = &back.bbox;
                    for p in &start.pieces {
                        assert!(b.min_y <= p.bbox.min_y && b.max_y >= p.bbox.max_y);
                    }
                    if start.pieces.iter().all(|p| p.kind != "jigsaw") {
                        assert_eq!(*b, start.bbox, "{}", start.structure);
                    }
                    assert_eq!(back.pieces.len(), start.pieces.len());
                    for (a, b) in start.pieces.iter().zip(&back.pieces) {
                        kinds.insert(a.kind);
                        assert_eq!(describe(a), describe(b), "{}", start.structure);
                    }
                    assert_eq!(start_to_nbt(&start, 0), start_to_nbt(back, 0));
                }
            }
        }
        eprintln!("{} structures, {} piece types", names.len(), kinds.len());
        let missing: Vec<_> = KINDS.iter().filter(|k| !kinds.contains(*k)).collect();
        assert!(missing.is_empty(), "piece types never seen {missing:?}");
    }

    #[test]
    fn upgrading_chunks_keep_saved_starts_and_only_take_new_ones_below_zero() {
        let g = WorldGenerator::new(Dimension::Overworld, 12345).unwrap();
        let plain = StructureGenerator::new(&g);
        // One chunk whose own start reaches above zero and one whose start fits below.
        let fits = |s: &StructureStart| s.bbox.min_y >= -64 && s.bbox.max_y <= -1;
        let mut above = None;
        let mut below = None;
        for i in 0..40_000 {
            let pos = ChunkPos::new(i % 200, i / 200);
            for s in plain.starts_in_chunk(pos) {
                let slot = if fits(&s) { &mut below } else { &mut above };
                slot.get_or_insert(s);
            }
            if above.is_some() && below.is_some() {
                break;
            }
        }
        let (above, below) = (above.unwrap(), below.unwrap());
        assert_ne!(above.chunk, below.chunk);
        let names = |rerun: bool, structures: Compound, pos: ChunkPos| {
            let sg = StructureGenerator::for_world(&g);
            sg.set_saved_starts(Arc::new(move |_| {
                Some(SavedStarts {
                    structures: structures.clone(),
                    rerun,
                    limit: Some((-64, -1)),
                })
            }));
            let list = sg.cached_starts(pos);
            list.iter()
                .map(|s| (s.structure.clone(), s.bbox))
                .collect::<Vec<_>>()
        };
        let own = |s: &StructureStart| (s.structure.clone(), s.bbox);
        // A new start above zero is dropped, one below zero stays.
        assert!(!names(true, Compound::new(), above.chunk).contains(&own(&above)));
        assert!(names(true, Compound::new(), below.chunk).contains(&own(&below)));
        // The saved start of an old chunk stays wherever it is.
        assert_eq!(
            names(true, chunk_of(&above), above.chunk)
                .iter()
                .filter(|s| **s == own(&above))
                .count(),
            1
        );
        // A chunk past the step makes none again.
        assert!(names(false, Compound::new(), below.chunk).is_empty());
        // The starts of the world stay apart from the ones the seed gives.
        assert!(
            plain
                .cached_starts(above.chunk)
                .iter()
                .any(|s| own(s) == own(&above))
        );
    }
}
