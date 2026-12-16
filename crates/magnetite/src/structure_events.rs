use crate::plugin_gen::{read_content, write_content};
use magnetite_anvil::ProtoContent;
use magnetite_entity::plugin_hooks::ids;
use magnetite_jvm::Bridge;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::ChunkPos;
use magnetite_worldgen::structure::StructureStart;
use magnetite_worldgen::structure::events::{Placement, StructureEvents, Transformed};
use magnetite_worldgen::structure::level::{BlockEntity, EntitySpawn};
use std::sync::OnceLock;

// The bridge of the running server. Worlds generate on threads of their own.
static BRIDGE: OnceLock<Bridge> = OnceLock::new();

/// Lets the worlds reach plugins.
pub(crate) fn init(bridge: Bridge) {
    let _ = BRIDGE.set(bridge);
    magnetite_anvil::on_dropped(|world, lost| {
        if !bridge_listens(ids::BLOCK_ENTITY_LOST) {
            return;
        }
        let payloads = lost.iter().filter_map(|tag| describe_lost(world, tag));
        for payload in payloads {
            if let Some(b) = BRIDGE.get() {
                b.event(ids::BLOCK_ENTITY_LOST, &payload);
            }
        }
    });
}

fn bridge_listens(id: u16) -> bool {
    BRIDGE.get().is_some_and(|b| b.listening(id))
}

// The world, type, position and plugin data of a block entity that goes away.
fn describe_lost(world: u8, tag: &Compound) -> Option<Vec<u8>> {
    let at = |k: &str| tag.get(k).and_then(Tag::as_i64).map(|v| v as i32);
    let mut w = WireWriter::new();
    w.int(i32::from(world))
        .str(magnetite_data::dims::key_of(world))
        .str(tag.get("id")?.as_str()?)
        .int(at("x")?)
        .int(at("y")?)
        .int(at("z")?);
    let values = tag.get("PublicBukkitValues").and_then(Tag::as_compound);
    let mut bytes = Vec::new();
    let held = Tag::Compound(values.cloned().unwrap_or_default());
    magnetite_nbt::write_network(&mut bytes, Some(&held));
    w.bytes(&bytes);
    Some(w.finish())
}

/// Asks plugins about the structures of a world.
pub(crate) struct StructureWatch {
    pub world: u8,
}

// What plugins did with an entity of a structure.
const REFUSED: i32 = 0;
const KEPT: i32 = 1;

impl StructureWatch {
    fn ask(&self, id: u16, build: impl FnOnce(&mut WireWriter)) -> Option<Vec<u8>> {
        let bridge = BRIDGE.get().filter(|b| b.listening(id))?;
        let mut w = WireWriter::new();
        w.int(i32::from(self.world));
        build(&mut w);
        bridge.event(id, &w.finish())
    }
}

fn describe(w: &mut WireWriter, start: &StructureStart, chunk: ChunkPos) {
    let b = start.bbox;
    w.str(&start.structure).int(chunk.x).int(chunk.z);
    for v in [b.min_x, b.min_y, b.min_z, b.max_x, b.max_y, b.max_z] {
        w.int(v);
    }
}

impl StructureEvents for StructureWatch {
    fn starts(&self, start: &StructureStart) -> bool {
        let answer = self.ask(ids::STRUCTURE_START, |w| describe(w, start, start.chunk));
        answer.is_none_or(|a| a.first() != Some(&1))
    }

    fn places(&self, start: &StructureStart, chunk: ChunkPos, command: bool) -> Option<i32> {
        let answer = self.ask(ids::STRUCTURE_PLACE, |w| {
            describe(w, start, chunk);
            w.int(i32::from(command));
        })?;
        WireReader::new(&answer).int().filter(|token| *token != 0)
    }

    fn transform(&self, token: i32, placement: &Placement) -> Option<Transformed> {
        let answer = self.ask(ids::STRUCTURE_TRANSFORM, |w| {
            w.int(token);
            write_placement(w, placement);
        })?;
        read_transformed(&mut WireReader::new(&answer), placement)
    }
}

fn write_placement(w: &mut WireWriter, p: &Placement) {
    w.int(p.chunk.x).int(p.chunk.z).int(p.min_y);
    w.int(p.before.len() as i32);
    for state in &p.before {
        w.int(*state as i32);
    }
    w.int(p.blocks.len() as i32);
    for ((x, y, z), state) in &p.blocks {
        w.int(*x).int(*y).int(*z).int(*state as i32);
    }
    let content = ProtoContent {
        block_entities: p.tiles.iter().map(|b| b.nbt.clone()).collect(),
        entities: p.entities.iter().map(EntitySpawn::to_nbt).collect(),
        ..Default::default()
    };
    write_content(w, &content, p.chunk);
}

fn read_transformed(r: &mut WireReader<'_>, p: &Placement) -> Option<Transformed> {
    let mut out = Transformed::default();
    for _ in 0..r.int()? {
        out.states.push(r.int()? as u32);
    }
    let fates: Vec<i32> = p.entities.iter().map_while(|_| r.int()).collect();
    let (tiles, saved) = read_content(r, p.chunk).ok()?;
    out.tiles = tiles.into_iter().filter_map(tile_of).collect();
    let mut saved = saved.into_iter();
    for (e, fate) in p.entities.iter().zip(fates) {
        match fate {
            REFUSED => {}
            KEPT => out.entities.push(e.clone()),
            _ => out.entities.push(spawn_of(saved.next()?, e.fresh)?),
        }
    }
    // Entities that plugins added.
    out.entities
        .extend(saved.filter_map(|nbt| spawn_of(nbt, false)));
    Some(out)
}

fn tile_of(nbt: Compound) -> Option<BlockEntity> {
    let at = |k: &str| nbt.get(k).and_then(Tag::as_i64).map(|v| v as i32);
    Some(BlockEntity {
        pos: (at("x")?, at("y")?, at("z")?),
        id: nbt.get("id")?.as_str()?.to_owned(),
        nbt,
    })
}

fn spawn_of(nbt: Compound, fresh: bool) -> Option<EntitySpawn> {
    let id = nbt.get("id")?.as_str()?.to_owned();
    let Some(Tag::List(at)) = nbt.get("Pos") else {
        return None;
    };
    let block = |i: usize| match at.get(i) {
        Some(Tag::Double(v)) => Some(v.floor() as i32),
        _ => None,
    };
    let pos = (block(0)?, block(1)?, block(2)?);
    Some(EntitySpawn {
        id,
        pos,
        nbt: Some(nbt),
        fresh,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lost_block_entities_keep_their_plugin_data() {
        let mut bed = Compound::new();
        bed.insert("id".into(), Tag::from("minecraft:bed"));
        for (key, value) in [("x", 1), ("y", -60)] {
            bed.insert(key.into(), Tag::Int(value));
        }
        assert!(describe_lost(1, &bed).is_none());
        bed.insert("z".into(), Tag::Int(3));
        let mut values = Compound::new();
        values.insert("a:b".into(), Tag::Int(7));
        bed.insert("PublicBukkitValues".into(), Tag::Compound(values.clone()));
        let sent = describe_lost(1, &bed).expect("a payload");
        let mut r = WireReader::new(&sent);
        assert_eq!(r.int(), Some(1));
        assert_eq!(r.str(), Some(magnetite_data::dims::key_of(1)));
        assert_eq!(r.str(), Some("minecraft:bed"));
        assert_eq!([r.int(), r.int(), r.int()], [Some(1), Some(-60), Some(3)]);
        let held = r.bytes().expect("the values");
        let held = magnetite_nbt::read_network(&mut &*held).expect("nbt");
        assert_eq!(held, Some(Tag::Compound(values)));
    }

    #[test]
    fn plugin_changes_come_back() {
        let kept = EntitySpawn::mob("minecraft:witch", (1, 64, 2));
        let mut named = kept.to_nbt();
        named.insert("CustomName".into(), Tag::String("Wanda".into()));
        let chunk = ChunkPos::new(0, 0);
        let mut chest = BlockEntity::new((1, 64, 2), "minecraft:chest");
        chest
            .nbt
            .insert("LootTable".into(), Tag::String("a:b".into()));
        let placement = Placement {
            chunk,
            min_y: 0,
            before: vec![5, 6],
            blocks: vec![((1, 64, 2), 7)],
            tiles: vec![chest],
            entities: vec![kept.clone(), kept.clone(), kept.clone()],
        };

        let mut sent = WireWriter::new();
        write_placement(&mut sent, &placement);
        let sent = sent.finish();
        let mut r = WireReader::new(&sent);
        let head: Vec<i32> = (0..11).map_while(|_| r.int()).collect();
        assert_eq!(head, [0, 0, 0, 2, 5, 6, 1, 1, 64, 2, 7]);
        let (tiles, entities) = read_content(&mut r, chunk).expect("the content");
        assert_eq!((tiles.len(), entities.len()), (1, 3));

        let mut w = WireWriter::new();
        w.int(2).int(5).int(7).int(KEPT).int(REFUSED).int(2);
        let content = ProtoContent {
            block_entities: tiles,
            entities: vec![named.clone(), kept.to_nbt()],
            ..Default::default()
        };
        write_content(&mut w, &content, chunk);
        let answer = w.finish();
        let got = read_transformed(&mut WireReader::new(&answer), &placement).expect("an answer");

        assert_eq!(got.states, [5, 7]);
        assert_eq!(got.tiles[0].pos, (1, 64, 2));
        let table = got.tiles[0].nbt.get("LootTable").and_then(Tag::as_str);
        assert_eq!(table, Some("a:b"));
        assert_eq!(got.entities.len(), 3);
        assert_eq!(got.entities[0], kept);
        assert_eq!(got.entities[1].nbt, Some(named));
        assert!(got.entities[1].fresh && !got.entities[2].fresh);
        assert_eq!(got.entities[2].pos, (1, 64, 2));
    }
}
