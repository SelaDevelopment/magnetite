// Op 138 of the ABI 4 host call, the structure templates behind the Bukkit structure manager.

use crate::gm_blocks::live::{self, Placement};
use crate::host::GameHost;
use crate::host_ops::NOT_NOW;
use crate::world_access;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_worldgen::structure::template::Template;
use magnetite_worldgen::structure::{Mirror, Rotation};
use std::sync::Arc;

/// Kinds of op 138.
mod kind {
    pub const LOAD: i32 = 0;
    pub const CACHED: i32 = 1;
    pub const REGISTER: i32 = 2;
    pub const UNREGISTER: i32 = 3;
    pub const FILE: i32 = 4;
    pub const SAVE: i32 = 5;
    pub const INFO: i32 = 6;
    pub const FILL: i32 = 7;
    pub const PLACE: i32 = 8;
    pub const PROCESS: i32 = 9;
}

/// Reads a compound in network form.
pub(crate) fn compound(r: &mut WireReader<'_>) -> Result<Compound, i32> {
    let mut b = r.bytes().ok_or(-1)?;
    match magnetite_nbt::read_network(&mut b) {
        Ok(Some(Tag::Compound(c))) => Ok(c),
        Ok(None) => Ok(Compound::new()),
        _ => Err(-1),
    }
}

fn put_compound(w: &mut WireWriter, c: &Compound) {
    let mut bytes = Vec::new();
    magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(c.clone())));
    w.bytes(&bytes);
}

fn rotation(i: i32) -> Rotation {
    match i {
        1 => Rotation::Cw90,
        2 => Rotation::Cw180,
        3 => Rotation::Ccw90,
        _ => Rotation::None,
    }
}

fn mirror(i: i32) -> Mirror {
    match i {
        1 => Mirror::LeftRight,
        2 => Mirror::FrontBack,
        _ => Mirror::None,
    }
}

// A template name as vanilla accepts it, the minecraft namespace for a bare path.
fn valid_name(name: &str) -> Result<&str, i32> {
    magnetite_worldgen::structure::template::parse_id(name)
        .map(|_| name)
        .ok_or(-1)
}

/// How plugin code wants a template placed, after Java drew the random parts.
struct Request {
    pos: [i32; 3],
    template: Template,
    palette: usize,
    // One byte per block of the palette, zero drops the block, empty keeps all.
    keep: Vec<u8>,
    rotation: Rotation,
    mirror: Mirror,
    entities: bool,
    seed: i64,
}

impl Request {
    fn read(r: &mut WireReader<'_>) -> Result<Request, i32> {
        let pos = [r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?];
        let template = Template::from_nbt(&compound(r)?);
        let palette = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
        let keep = r.bytes().ok_or(-1)?.to_vec();
        let rotation = rotation(r.int().ok_or(-1)?);
        let mirror = mirror(r.int().ok_or(-1)?);
        let entities = r.int().ok_or(-1)? != 0;
        let seed = r.long().ok_or(-1)?;
        if !template.palettes.is_empty() && palette >= template.palettes.len() {
            return Err(-1);
        }
        Ok(Request {
            pos,
            template,
            palette,
            keep,
            rotation,
            mirror,
            entities,
            seed,
        })
    }

    // The template with only the chosen palette and the kept blocks of it.
    fn narrowed(&self) -> Template {
        let mut t = self.template.clone();
        if let Some(list) = t.palettes.get(self.palette) {
            let kept = list
                .iter()
                .enumerate()
                .filter(|(i, _)| self.keep.is_empty() || self.keep.get(*i).is_some_and(|&k| k != 0))
                .map(|(_, b)| b.clone())
                .collect();
            t.palettes = vec![kept];
        }
        t
    }

    fn placement(&self) -> Placement {
        Placement {
            mirror: self.mirror,
            rotation: self.rotation,
            ignore_entities: !self.entities,
            known_shape: false,
            integrity: None,
            seed: self.seed,
            // Like Paper, a plugin placement only tells the clients.
            flags: magnetite_block::flags::CLIENTS,
        }
    }
}

// Writes the size, the palettes and the entities of a template for the Java structure.
fn write_info(t: &Template, w: &mut WireWriter) {
    w.int(t.size.0).int(t.size.1).int(t.size.2);
    w.int(t.palettes.len() as i32);
    for p in &t.palettes {
        w.int(p.len() as i32);
        for b in p {
            w.int(b.pos.0).int(b.pos.1).int(b.pos.2).int(b.state as i32);
            match &b.nbt {
                Some(n) => put_compound(w, n),
                None => {
                    w.bytes(&[]);
                }
            }
        }
    }
    w.int(t.entities.len() as i32);
    for e in &t.entities {
        w.double(e.pos.0);
        w.double(e.pos.1);
        w.double(e.pos.2);
        w.int(e.block_pos.0).int(e.block_pos.1).int(e.block_pos.2);
        put_compound(w, &e.nbt);
    }
}

impl GameHost {
    /// Op 138, structure templates.
    pub(crate) fn template_call(
        &self,
        world: i32,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        match r.int().ok_or(-1)? {
            kind::LOAD => {
                let name = valid_name(r.str().ok_or(-1)?)?.to_owned();
                let register = r.int().ok_or(-1)? != 0;
                let only_cached = r.int().ok_or(-1)? != 0;
                let key = name.strip_prefix("minecraft:").unwrap_or(&name).to_owned();
                let cached = Template::cached_names().contains(&key);
                if only_cached && !cached {
                    w.int(0);
                    return Ok(());
                }
                let t = Template::load(&name);
                // A load that should not register leaves the cache as it was.
                if !register && !cached {
                    Template::forget(&name);
                }
                match t {
                    Some(t) => {
                        w.int(1);
                        put_compound(w, &t.to_nbt());
                    }
                    None => {
                        w.int(0);
                    }
                }
            }
            kind::CACHED => {
                let names = Template::cached_names();
                w.int(names.len() as i32);
                for n in names {
                    let full = if n.contains(':') {
                        n
                    } else {
                        format!("minecraft:{n}")
                    };
                    w.str(&full);
                }
            }
            kind::REGISTER => {
                let name = valid_name(r.str().ok_or(-1)?)?.to_owned();
                let t = Template::from_nbt(&compound(r)?);
                Template::store(&name, Arc::new(t));
            }
            kind::UNREGISTER => {
                let name = valid_name(r.str().ok_or(-1)?)?.to_owned();
                Template::forget(&name);
            }
            kind::FILE => {
                let name = valid_name(r.str().ok_or(-1)?)?.to_owned();
                let root = world_access::game_mut(|g| g.store.root.clone()).ok_or(NOT_NOW)?;
                let path = Template::file_path(&root.join("generated"), &name).ok_or(-1)?;
                w.str(&path.to_string_lossy());
            }
            kind::SAVE => {
                let name = valid_name(r.str().ok_or(-1)?)?.to_owned();
                let root = world_access::game_mut(|g| g.store.root.clone()).ok_or(NOT_NOW)?;
                w.int(i32::from(Template::save_in(&root.join("generated"), &name)));
            }
            kind::INFO => {
                let t = Template::from_nbt(&compound(r)?);
                put_compound(w, &t.to_nbt());
                write_info(&t, w);
            }
            kind::FILL => {
                let dim = self.world_dim(world).ok_or(-1)?;
                let origin = [r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?];
                let size = [r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?];
                let entities = r.int().ok_or(-1)? != 0;
                let author = r.str().ok_or(-1)?.to_owned();
                if size.iter().any(|&v| v < 1) {
                    return Err(-1);
                }
                let mut t = world_access::game_mut(|g| {
                    g.with_dim(dim, |g| {
                        crate::gm_blocks::structure::capture(g, origin, size, entities, &[])
                    })
                })
                .ok_or(NOT_NOW)?
                .ok_or(-1)?;
                t.author = author;
                put_compound(w, &t.to_nbt());
                write_info(&t, w);
            }
            kind::PLACE => {
                let dim = self.world_dim(world).ok_or(-1)?;
                let req = Request::read(r)?;
                let t = req.narrowed();
                let done = world_access::game_mut(|g| {
                    g.with_dim(dim, |g| live::place(g, &t, req.pos, &req.placement()))
                })
                .ok_or(NOT_NOW)?
                .ok_or(-1)?;
                w.int(i32::from(done));
            }
            kind::PROCESS => {
                let req = Request::read(r)?;
                let t = req.narrowed();
                let placement = req.placement();
                let (_, blocks) = live::processed(&t, req.pos, &placement);
                w.int(blocks.len() as i32);
                for (p, s, nbt) in blocks {
                    let state = magnetite_worldgen::structure::states::rotate(
                        magnetite_worldgen::structure::states::mirror(s, req.mirror),
                        req.rotation,
                    );
                    w.int(p[0]).int(p[1]).int(p[2]).int(state as i32);
                    match nbt {
                        Some(n) => put_compound(w, &n),
                        None => {
                            w.bytes(&[]);
                        }
                    }
                }
                let entities = if req.entities {
                    live::placed_entities(&t, req.pos, &placement)
                } else {
                    Vec::new()
                };
                w.int(entities.len() as i32);
                for tag in entities {
                    put_compound(w, &tag);
                }
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Template {
        use magnetite_worldgen::structure::template::BlockInfo;
        let stone = magnetite_data::blocks::default_state("stone").unwrap();
        let dirt = magnetite_data::blocks::default_state("dirt").unwrap();
        let blocks = vec![
            BlockInfo {
                pos: (0, 0, 0),
                state: stone,
                nbt: None,
            },
            BlockInfo {
                pos: (1, 0, 0),
                state: dirt,
                nbt: None,
            },
        ];
        Template::from_blocks((2, 1, 1), blocks, Vec::new(), String::new())
    }

    #[test]
    fn a_keep_mask_drops_blocks_of_the_chosen_palette() {
        let t = sample();
        let req = Request {
            pos: [10, 64, 10],
            template: t,
            palette: 0,
            keep: vec![1, 0],
            rotation: Rotation::None,
            mirror: Mirror::None,
            entities: false,
            seed: 1,
        };
        let narrowed = req.narrowed();
        assert_eq!(narrowed.palettes.len(), 1);
        assert_eq!(narrowed.palettes[0].len(), 1);
        let (_, placed) = live::processed(&narrowed, req.pos, &req.placement());
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].0, [10, 64, 10]);
    }

    #[test]
    fn templates_round_trip_through_their_compound() {
        let t = sample();
        let back = Template::from_nbt(&t.to_nbt());
        assert_eq!(back.size, (2, 1, 1));
        assert_eq!(back.palettes[0].len(), 2);
        let mut w = WireWriter::new();
        write_info(&back, &mut w);
        let bytes = w.finish();
        let mut r = WireReader::new(&bytes);
        assert_eq!([r.int(), r.int(), r.int()], [Some(2), Some(1), Some(1)]);
        assert_eq!(r.int(), Some(1));
        assert_eq!(r.int(), Some(2));
    }
}
