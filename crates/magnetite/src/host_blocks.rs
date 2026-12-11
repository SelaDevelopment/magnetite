// Block facts and block entity data for the ABI 4 host call.

use crate::host_ops::Pending;
use crate::world_access;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::{BlockEntity, local_key};

/// Op 18, the sound group of a block state.
pub(crate) fn sound(r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
    let state = u32::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
    if state >= magnetite_data::blocks::STATE_COUNT {
        return Err(-1);
    }
    let s = magnetite_data::block_data::sound(state);
    w.double(f64::from(s.volume));
    w.double(f64::from(s.pitch));
    w.str(s.break_sound)
        .str(s.step)
        .str(s.place)
        .str(s.hit)
        .str(s.fall);
    Ok(())
}

/// Op 19, the collision boxes of a block state.
pub(crate) fn shape(r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
    let state = u32::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
    let boxes = magnetite_data::blocks::collision_boxes(state);
    w.int(boxes.len() as i32);
    for b in boxes {
        for v in b {
            w.double(*v);
        }
    }
    Ok(())
}

/// Op 20, the block entity at a position as its type and network NBT.
pub(crate) fn entity_get(dim: u8, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
    let pos = [r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?];
    let (kind, data) = world_access::with_chunk(dim, [pos[0] >> 4, pos[2] >> 4], |c| {
        c.block_entities
            .get(&local_key(pos[0], pos[1], pos[2]))
            .map(|be| (be.kind.clone(), be.data.clone()))
    })?
    .ok_or(-1)?;
    let mut bytes = Vec::new();
    magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(data)));
    w.str(&kind).bytes(&bytes);
    Ok(())
}

/// Op 21, queues new data for the block entity at a position.
pub(crate) fn entity_set(dim: u8, r: &mut WireReader<'_>) -> Result<Pending, i32> {
    let pos = [r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?];
    let kind = r.str().ok_or(-1)?.to_owned();
    let mut bytes = r.bytes().ok_or(-1)?;
    let data = match magnetite_nbt::read_network(&mut bytes) {
        Ok(Some(Tag::Compound(c))) => c,
        _ => Compound::new(),
    };
    Ok(Pending::BlockEntity {
        dim,
        pos,
        be: BlockEntity { kind, data },
    })
}
