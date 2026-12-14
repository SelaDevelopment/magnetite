// Placement of template pieces that have hand written post processing.

use super::geom::{BoundingBox, Mirror, Pos, transform};
use super::legacy::template_piece::{Ignore, Special, TemplatePiece};
use super::level::{BlockEntity, EntitySpawn, Level};
use super::place::{Processor, Rule, Settings, ignore_list, place_template, replace_rule};
use super::states;
use super::template::Template;
use crate::generator::HeightmapKind;
use crate::random::{Random, RandomSource, WorldgenRandom, XoroshiroRandomSource};
use magnetite_nbt::{Compound, Tag};

const RANDOMIZABLE: [&str; 3] = [
    "minecraft:chest",
    "minecraft:trapped_chest",
    "minecraft:barrel",
];

// Sets a loot table on a container block entity that exists at a position.
fn set_loot(level: &mut Level<'_, '_>, random: &mut impl RandomSource, pos: Pos, table: &str) {
    if let Some(be) = level.out.block_entity_mut(pos)
        && RANDOMIZABLE.contains(&be.id.as_str())
    {
        be.set_loot(table, random.next_long());
    }
}

fn spawn(level: &mut Level<'_, '_>, id: &str, pos: Pos) {
    level.out.entities.push(EntitySpawn {
        id: id.into(),
        pos,
        nbt: None,
        fresh: false,
    });
}

// Data of the item frame with an elytra, which faces south in the unturned template.
fn elytra_frame(pos: Pos, rotation: super::geom::Rotation) -> Compound {
    use super::geom::Rotation;
    let facing = match rotation {
        Rotation::None => 3,
        Rotation::Cw90 => 4,
        Rotation::Cw180 => 2,
        Rotation::Ccw90 => 5,
    };
    let mut item = Compound::new();
    item.insert("id".into(), Tag::String("minecraft:elytra".into()));
    item.insert("count".into(), Tag::Int(1));
    let mut c = Compound::new();
    c.insert("Facing".into(), Tag::Byte(facing));
    c.insert("Item".into(), Tag::Compound(item));
    c.insert("block_pos".into(), Tag::IntArray(vec![pos.0, pos.1, pos.2]));
    c
}

fn is_water(s: u32) -> bool {
    magnetite_data::blocks::fluid(s) == magnetite_data::blocks::Fluid::Water
}

fn ocean_ruin_height(level: &Level<'_, '_>, pos: Pos, corner: Pos) -> i32 {
    let (x0, x1) = (pos.0.min(corner.0), pos.0.max(corner.0));
    let (z0, z1) = (pos.2.min(corner.2), pos.2.max(corner.2));
    let top = pos.1 - 1;
    let (mut min_y, mut area) = (512, 0);
    for z in z0..=z1 {
        for x in x0..=x1 {
            let mut y = pos.1 - 1;
            let mut s = level.get(x, y, z);
            while (states::is_air(s)
                || is_water(s)
                || super::place::block_tag("ice").contains(states::block_name(s)))
                && y > level.min_y() + 1
            {
                y -= 1;
                s = level.get(x, y, z);
            }
            min_y = min_y.min(y);
            if y < top - 2 {
                area += 1;
            }
        }
    }
    let width = (pos.0 - corner.0).abs();
    if top - min_y > 2 && area > width - 2 {
        min_y + 1
    } else {
        pos.1
    }
}

fn marker(
    level: &mut Level<'_, '_>,
    random: &mut WorldgenRandom,
    tp: &TemplatePiece,
    chunk_box: &BoundingBox,
    meta: &str,
    pos: Pos,
) {
    let below = (pos.0, pos.1 - 1, pos.2);
    match &tp.special {
        Special::Shipwreck { .. } => {
            let table = match meta {
                "map_chest" => "minecraft:chests/shipwreck_map",
                "treasure_chest" => "minecraft:chests/shipwreck_treasure",
                "supply_chest" => "minecraft:chests/shipwreck_supply",
                _ => return,
            };
            set_loot(level, random, below, table);
        }
        Special::Igloo if meta == "chest" => {
            level.set(pos.0, pos.1, pos.2, 0);
            set_loot(level, random, below, "minecraft:chests/igloo_chest");
        }
        Special::OceanRuin { large, .. } => {
            if meta == "chest" {
                let wl = is_water(level.get(pos.0, pos.1, pos.2));
                let s = states::state_with(
                    "minecraft:chest",
                    &[("waterlogged", if wl { "true" } else { "false" })],
                );
                level.set(pos.0, pos.1, pos.2, s);
                let mut be = BlockEntity::new(pos, "minecraft:chest");
                let table = if *large {
                    "minecraft:chests/underwater_ruin_big"
                } else {
                    "minecraft:chests/underwater_ruin_small"
                };
                be.set_loot(table, random.next_long());
                level.out.put_block_entity(be);
            } else if meta == "drowned" {
                let drowned = EntitySpawn::mob("minecraft:drowned", pos);
                level.out.entities.push(drowned);
                let s = if pos.1 > level.sea_level() {
                    0
                } else {
                    states::state("minecraft:water")
                };
                level.set(pos.0, pos.1, pos.2, s);
            }
        }
        Special::EndCity(_) => {
            if meta.starts_with("Chest") {
                if chunk_box.is_inside(below.0, below.1, below.2) {
                    set_loot(level, random, below, "minecraft:chests/end_city_treasure");
                }
            } else if chunk_box.is_inside(pos.0, pos.1, pos.2) {
                if meta.starts_with("Sentry") {
                    spawn(level, "minecraft:shulker", pos);
                } else if meta.starts_with("Elytra") {
                    spawn(level, "minecraft:item_frame", pos);
                    if let Some(e) = level.out.entities.last_mut() {
                        e.nbt = Some(elytra_frame(pos, tp.rotation));
                    }
                }
            }
        }
        Special::Mansion => mansion_marker(level, random, tp, chunk_box, meta, pos),
        _ => {}
    }
}

fn mansion_marker(
    level: &mut Level<'_, '_>,
    random: &mut WorldgenRandom,
    tp: &TemplatePiece,
    chunk_box: &BoundingBox,
    meta: &str,
    pos: Pos,
) {
    use super::geom::Direction;
    if meta.starts_with("Chest") {
        let side = match meta {
            "ChestWest" => Some(Direction::West),
            "ChestEast" => Some(Direction::East),
            "ChestSouth" => Some(Direction::South),
            "ChestNorth" => Some(Direction::North),
            _ => None,
        };
        let state = side.map(|d| {
            states::state_with(
                "minecraft:chest",
                &[("facing", d.rotate(tp.rotation).name())],
            )
        });
        super::ops::create_chest_at(
            level,
            chunk_box,
            random,
            pos,
            "minecraft:chests/woodland_mansion",
            state,
        );
        return;
    }
    let mobs: Vec<&str> = match meta {
        "Mage" => vec!["minecraft:evoker"],
        "Warrior" => vec!["minecraft:vindicator"],
        "Group of Allays" => {
            let n = XoroshiroRandomSource::new(1).next_int_bound(3) + 1;
            vec!["minecraft:allay"; n as usize]
        }
        _ => return,
    };
    for id in mobs {
        level.out.entities.push(EntitySpawn::mob(id, pos));
        level.set(pos.0, pos.1, pos.2, 0);
    }
}

#[allow(clippy::too_many_arguments)]
fn place_with_markers(
    level: &mut Level<'_, '_>,
    random: &mut WorldgenRandom,
    tp: &TemplatePiece,
    template: &Template,
    position: Pos,
    reference: Pos,
    settings: &Settings,
    chunk_box: &BoundingBox,
) {
    if !place_template(
        level, random, template, position, reference, settings, chunk_box,
    ) {
        return;
    }
    for (p, meta) in template.data_markers(position, tp.rotation, tp.pivot, tp.mirror) {
        if chunk_box.is_inside(p.0, p.1, p.2) {
            marker(level, random, tp, chunk_box, &meta, p);
        }
    }
}

/// Places a template piece, adjusting its height first when the piece type needs it.
pub fn place_template_piece(
    level: &mut Level<'_, '_>,
    random: &mut WorldgenRandom,
    tp: &TemplatePiece,
    reference: Pos,
    chunk_box: &BoundingBox,
) {
    let Some(template) = Template::load(&tp.template) else {
        return;
    };
    if let Special::Portal { .. } = &tp.special {
        super::portal::place_portal(level, random, tp, &template, reference, chunk_box);
        return;
    }
    let mut position = tp.pos;
    let mut settings = Settings {
        rotation: tp.rotation,
        mirror: tp.mirror,
        pivot: tp.pivot,
        processors: vec![
            Processor::BlockIgnore(ignore_list(tp.ignore)),
            Processor::JigsawReplacement,
        ],
        waterlogging: !tp.liquid_ignore,
        known_shape: false,
        ignore_entities: matches!(tp.special, Special::EndCity(_)),
        finalize_entities: false,
    };
    let mut cb = *chunk_box;
    match &tp.special {
        Special::OceanRuin { warm, .. } => {
            let (from, to, loot) = if *warm {
                (
                    "minecraft:sand",
                    "minecraft:suspicious_sand",
                    "minecraft:archaeology/ocean_ruin_warm",
                )
            } else {
                (
                    "minecraft:gravel",
                    "minecraft:suspicious_gravel",
                    "minecraft:archaeology/ocean_ruin_cold",
                )
            };
            let mut rule: Rule = replace_rule(from, None, to);
            rule.set_loot(loot);
            settings.processors = vec![
                Processor::BlockRot(tp.integrity.unwrap_or(1.0), None),
                Processor::BlockIgnore(ignore_list(Ignore::StructureAndAir)),
                Processor::Capped(Box::new(Processor::Rule(vec![rule])), 5),
                Processor::JigsawReplacement,
            ];
            let h = level.height(HeightmapKind::OceanFloorWg, position.0, position.2);
            position.1 = h;
            let c = transform(
                (template.size.0 - 1, 0, template.size.2 - 1),
                Mirror::None,
                tp.rotation,
                (0, 0, 0),
            );
            let corner = (c.0 + position.0, c.1 + position.1, c.2 + position.2);
            position.1 = ocean_ruin_height(level, position, corner);
        }
        Special::Shipwreck { beached } => {
            let too_big = template.size.0 > 32 || template.size.1 > 32;
            let mut adj = tp.adjusted.lock().unwrap_or_else(|e| e.into_inner());
            if adj.is_none() && !too_big {
                let kind = if *beached {
                    HeightmapKind::WorldSurfaceWg
                } else {
                    HeightmapKind::OceanFloorWg
                };
                let (sx, sz) = (template.size.0, template.size.2);
                let base = sx * sz;
                let mut min_y = level.max_y() + 1;
                let mut mean = 0;
                if base == 0 {
                    mean = level.height(kind, position.0, position.2);
                } else {
                    for z in position.2..position.2 + sz {
                        for x in position.0..position.0 + sx {
                            let h = level.height(kind, x, z);
                            mean += h;
                            min_y = min_y.min(h);
                        }
                    }
                    mean /= base;
                }
                let y = if *beached {
                    min_y - template.size.1 / 2 - random.next_int_bound(3)
                } else {
                    mean
                };
                *adj = Some(y);
            }
            if let Some(y) = *adj {
                position.1 = y;
            }
        }
        Special::Igloo => {
            let (off, _) = igloo_offset(&tp.template);
            let rel = transform((3 - off.0, 0, -off.2), Mirror::None, tp.rotation, tp.pivot);
            let e = (position.0 + rel.0, position.2 + rel.2);
            let h = level.height(HeightmapKind::WorldSurfaceWg, e.0, e.1);
            position.1 += h - 90 - 1;
        }
        Special::NetherFossil => {
            let bb = template.bounding_box(position, tp.rotation, tp.pivot, tp.mirror);
            cb.encapsulate(&bb);
        }
        _ => {}
    }
    place_with_markers(
        level, random, tp, &template, position, reference, &settings, &cb,
    );
    match &tp.special {
        Special::Igloo if tp.template == "igloo/top" => {
            let rel = transform((3, 0, 5), Mirror::None, tp.rotation, tp.pivot);
            let t = (position.0 + rel.0, position.1 + rel.1, position.2 + rel.2);
            let below = level.get(t.0, t.1 - 1, t.2);
            if !states::is_air(below) && !states::is_block(below, "ladder") {
                level.set(t.0, t.1, t.2, states::state("minecraft:snow_block"));
            }
        }
        Special::NetherFossil => {
            let bb = template.bounding_box(position, tp.rotation, tp.pivot, tp.mirror);
            dried_ghast(level, random, &bb, &cb);
        }
        _ => {}
    }
}

fn igloo_offset(name: &str) -> (Pos, ()) {
    match name {
        "igloo/middle" => ((2, -3, 4), ()),
        "igloo/bottom" => ((0, -3, -2), ()),
        _ => ((0, 0, 0), ()),
    }
}

fn dried_ghast(
    level: &mut Level<'_, '_>,
    _random: &mut WorldgenRandom,
    bb: &BoundingBox,
    cb: &BoundingBox,
) {
    let c = bb.center();
    let mut r = Random::new(true, level.sg.seed())
        .fork_positional()
        .at(c.0, c.1, c.2);
    if r.next_float() < 0.5 {
        let x = bb.min_x + r.next_int_bound(bb.x_span());
        let y = bb.min_y;
        let z = bb.min_z + r.next_int_bound(bb.z_span());
        if states::is_air(level.get(x, y, z)) && cb.is_inside(x, y, z) {
            let rot = super::geom::Rotation::random(&mut r);
            let s = states::rotate(states::state("minecraft:dried_ghast"), rot);
            level.set(x, y, z, s);
        }
    }
}
