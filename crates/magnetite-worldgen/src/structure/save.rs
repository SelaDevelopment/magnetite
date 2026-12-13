// Vanilla saved form of starts and pieces. A piece with no saved form leaves its start unsaved.

use super::geom::{Direction, Mirror, Rotation};
use super::jigsaw::{Element, PoolPiece, Projection, SingleElement};
use super::legacy::template_piece::{Special, TemplatePiece};
use super::{Piece, PieceData, StructureStart};
use magnetite_nbt::{Compound, Tag};
use serde_json::Value;

fn text(s: &str) -> Tag {
    Tag::String(s.to_owned())
}

/// Name with the default namespace.
fn namespaced(s: &str) -> String {
    if s.contains(':') {
        s.to_owned()
    } else {
        format!("minecraft:{s}")
    }
}

/// Saved name of a rotation.
pub fn rotation_name(r: Rotation) -> &'static str {
    match r {
        Rotation::None => "NONE",
        Rotation::Cw90 => "CLOCKWISE_90",
        Rotation::Cw180 => "CLOCKWISE_180",
        Rotation::Ccw90 => "COUNTERCLOCKWISE_90",
    }
}

/// Saved name of a mirror.
pub fn mirror_name(m: Mirror) -> &'static str {
    match m {
        Mirror::None => "NONE",
        Mirror::LeftRight => "LEFT_RIGHT",
        Mirror::FrontBack => "FRONT_BACK",
    }
}

/// Horizontal data value of a direction, minus one for vertical ones.
fn data_value(d: Direction) -> i32 {
    match d {
        Direction::South => 0,
        Direction::West => 1,
        Direction::North => 2,
        Direction::East => 3,
        _ => -1,
    }
}

fn projection(p: Projection) -> Tag {
    text(match p {
        Projection::TerrainMatching => "terrain_matching",
        Projection::Rigid => "rigid",
    })
}

// JSON data such as an inline processor list, as NBT.
fn json_tag(v: &Value) -> Tag {
    match v {
        Value::Null => Tag::Compound(Compound::new()),
        Value::Bool(b) => Tag::from(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) if i32::try_from(i).is_ok() => Tag::Int(i as i32),
            Some(i) => Tag::Long(i),
            None => Tag::Double(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => Tag::String(s.clone()),
        Value::Array(a) => Tag::List(a.iter().map(json_tag).collect()),
        Value::Object(o) => {
            Tag::Compound(o.iter().map(|(k, v)| (k.clone(), json_tag(v))).collect())
        }
    }
}

fn element_tag(e: &Element) -> Tag {
    let mut c = Compound::new();
    match e {
        Element::Empty => {
            c.insert("element_type".into(), text("minecraft:empty_pool_element"));
        }
        Element::Single(SingleElement {
            location,
            legacy,
            processors,
            projection: p,
            liquid,
        }) => {
            let kind = if *legacy {
                "minecraft:legacy_single_pool_element"
            } else {
                "minecraft:single_pool_element"
            };
            c.insert("element_type".into(), text(kind));
            c.insert("location".into(), text(&namespaced(location)));
            let proc = match processors {
                Value::Null => text("minecraft:empty"),
                v => json_tag(v),
            };
            c.insert("processors".into(), proc);
            c.insert("projection".into(), projection(*p));
            if let Some(apply) = liquid {
                let name = if *apply {
                    "apply_waterlogging"
                } else {
                    "ignore_waterlogging"
                };
                c.insert("override_liquid_settings".into(), text(name));
            }
        }
        Element::List(list, p) => {
            c.insert("element_type".into(), text("minecraft:list_pool_element"));
            c.insert(
                "elements".into(),
                Tag::List(list.iter().map(|e| element_tag(e)).collect()),
            );
            c.insert("projection".into(), projection(*p));
        }
        Element::Feature(f, p) => {
            c.insert(
                "element_type".into(),
                text("minecraft:feature_pool_element"),
            );
            c.insert("feature".into(), text(&namespaced(f)));
            c.insert("projection".into(), projection(*p));
        }
    }
    Tag::Compound(c)
}

fn pool_piece(p: &PoolPiece, tag: &mut Compound) {
    tag.insert("PosX".into(), Tag::Int(p.position.0));
    tag.insert("PosY".into(), Tag::Int(p.position.1));
    tag.insert("PosZ".into(), Tag::Int(p.position.2));
    tag.insert("ground_level_delta".into(), Tag::Int(p.ground_level_delta));
    tag.insert("pool_element".into(), element_tag(&p.element));
    tag.insert("rotation".into(), text(rotation_name(p.rotation)));
    let junctions = p
        .junctions
        .iter()
        .map(|j| {
            let mut c = Compound::new();
            c.insert("source_x".into(), Tag::Int(j.source_x));
            c.insert("source_ground_y".into(), Tag::Int(j.source_ground_y));
            c.insert("source_z".into(), Tag::Int(j.source_z));
            c.insert("delta_y".into(), Tag::Int(j.delta_y));
            c.insert("dest_proj".into(), projection(j.dest));
            Tag::Compound(c)
        })
        .collect();
    tag.insert("junctions".into(), Tag::List(junctions));
    if !p.apply_waterlogging {
        tag.insert("liquid_settings".into(), text("ignore_waterlogging"));
    }
}

// Vanilla saves only the last part of an end city or mansion template name.
fn template_name(t: &TemplatePiece) -> String {
    let folder = match t.special {
        Special::EndCity(_) => "end_city/",
        Special::Mansion => "woodland_mansion/",
        _ => return namespaced(&t.template),
    };
    t.template
        .strip_prefix(folder)
        .unwrap_or(&t.template)
        .to_owned()
}

fn template_piece(t: &TemplatePiece, tag: &mut Compound) -> bool {
    let rot = text(rotation_name(t.rotation));
    tag.insert("TPX".into(), Tag::Int(t.pos.0));
    tag.insert("TPY".into(), Tag::Int(t.pos.1));
    tag.insert("TPZ".into(), Tag::Int(t.pos.2));
    tag.insert("Template".into(), text(&template_name(t)));
    match &t.special {
        Special::Igloo | Special::NetherFossil => {
            tag.insert("Rot".into(), rot);
        }
        Special::Mansion => {
            tag.insert("Rot".into(), rot);
            tag.insert("Mi".into(), text(mirror_name(t.mirror)));
        }
        Special::OceanRuin { warm, large } => {
            tag.insert("Rot".into(), rot);
            tag.insert("Integrity".into(), Tag::Float(t.integrity.unwrap_or(1.0)));
            tag.insert(
                "BiomeType".into(),
                text(if *warm { "WARM" } else { "COLD" }),
            );
            tag.insert("IsLarge".into(), Tag::from(*large));
        }
        Special::Shipwreck { beached } => {
            tag.insert("isBeached".into(), Tag::from(*beached));
            tag.insert("Rot".into(), rot);
            let adjusted = t.adjusted.lock().map_or(None, |a| *a);
            if let Some(y) = adjusted {
                tag.insert("TPY".into(), Tag::Int(y));
            }
            tag.insert("height_adjusted".into(), Tag::from(adjusted.is_some()));
        }
        Special::EndCity(overwrite) => {
            tag.insert("Rot".into(), rot);
            tag.insert("OW".into(), Tag::from(*overwrite));
        }
        Special::Portal {
            placement,
            cold,
            mossiness,
            air_pocket,
            overgrown,
            vines,
            blackstone,
        } => {
            // The generic fields above are replaced by the portal's own.
            tag.shift_remove("TPX");
            tag.shift_remove("TPY");
            tag.shift_remove("TPZ");
            tag.shift_remove("Template");
            tag.insert("Pos".into(), Tag::IntArray(vec![t.pos.0, t.pos.1, t.pos.2]));
            tag.insert("Template".into(), text(&namespaced(&t.template)));
            tag.insert("Rotation".into(), rot);
            tag.insert("Mirror".into(), text(mirror_name(t.mirror)));
            tag.insert("VerticalPlacement".into(), text(placement));
            let mut props = Compound::new();
            props.insert("cold".into(), Tag::from(*cold));
            props.insert("mossiness".into(), Tag::Float(*mossiness));
            props.insert("air_pocket".into(), Tag::from(*air_pocket));
            props.insert("overgrown".into(), Tag::from(*overgrown));
            props.insert("vines".into(), Tag::from(*vines));
            props.insert("replace_with_blackstone".into(), Tag::from(*blackstone));
            tag.insert("Properties".into(), Tag::Compound(props));
        }
        Special::None => return false,
    }
    true
}

/// Saved form of one piece, none when the piece type has no saved form yet.
pub fn piece_to_nbt(p: &Piece) -> Option<Compound> {
    let mut tag = Compound::new();
    tag.insert("id".into(), text(&namespaced(p.kind)));
    let b = &p.bbox;
    tag.insert(
        "BB".into(),
        Tag::IntArray(vec![b.min_x, b.min_y, b.min_z, b.max_x, b.max_y, b.max_z]),
    );
    tag.insert("O".into(), Tag::Int(p.orientation.map_or(-1, data_value)));
    tag.insert("GD".into(), Tag::Int(p.gen_depth));
    match &p.data {
        PieceData::Pool(pp) => pool_piece(pp, &mut tag),
        PieceData::Template(t) => {
            if !template_piece(t, &mut tag) {
                return None;
            }
        }
        PieceData::Custom(c) => {
            if !c.save(p, &mut tag) {
                return None;
            }
        }
        _ => return None,
    }
    Some(tag)
}

/// Saved form of a structure start with the number of chunks that reference it.
pub fn start_to_nbt(s: &StructureStart, references: i32) -> Option<Compound> {
    let children: Option<Vec<Tag>> = s
        .pieces
        .iter()
        .map(|p| piece_to_nbt(p).map(Tag::Compound))
        .collect();
    let mut c = Compound::new();
    c.insert("id".into(), text(&namespaced(&s.structure)));
    c.insert("ChunkX".into(), Tag::Int(s.chunk.x));
    c.insert("ChunkZ".into(), Tag::Int(s.chunk.z));
    c.insert("references".into(), Tag::Int(references));
    c.insert("Children".into(), Tag::List(children?));
    Some(c)
}
