use crate::cond::{BlockPred, block_matches};
use crate::dispatch::{CommandError, Ctx};
use crate::lang::tr;
use crate::util::{err, num};

type R = Result<i32, CommandError>;

// Update flags of block writes.
const NEIGHBOURS: u32 = 1;
const CLIENTS: u32 = 2;
const STRICT: u32 = 816;

// Whether a block fills its whole space.
fn full_collision(state: u32) -> bool {
    let cube = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
    magnetite_data::blocks::collision_boxes(state) == cube
}

// Runs a closure with the server in a dimension.
fn in_dim<T>(c: &mut Ctx, dim: &str, f: impl FnOnce(&mut Ctx) -> T) -> T {
    let here = c.server.current_dimension();
    let switch = here != dim && c.server.enter_dimension(dim);
    let r = f(c);
    if switch {
        c.server.enter_dimension(&here);
    }
    r
}

// A dimension argument.
fn dimension(c: &Ctx, arg: &str) -> Result<String, CommandError> {
    let Some(raw) = c.arg(arg) else {
        return Ok(c.env.dim.to_string());
    };
    let id = crate::state::normalize(raw);
    if !c.server.dimensions().contains(&id) {
        return Err(tr("argument.dimension.invalid", vec![crate::lang::text(&id)]).into());
    }
    Ok(id)
}

// A clone corner checked.
fn corner(c: &mut Ctx, dim: &str, arg: &str) -> Result<[i32; 3], CommandError> {
    let p = crate::args::block_pos(c.arg(arg).unwrap_or(""), c.source.pos, c.source.rot)?;
    in_dim(c, dim, |c| crate::util::loaded_pos(&*c.server, dim, p))
}

// Corners are taken as given so a reversed span checks no chunks.
fn has_chunks(c: &mut Ctx, dim: &str, a: [i32; 3], b: [i32; 3]) -> bool {
    let (min_y, max_y) = crate::util::y_range(dim);
    if b[1] < min_y || a[1] > max_y {
        return false;
    }
    in_dim(c, dim, |c| {
        ((a[0] >> 4)..=(b[0] >> 4))
            .all(|x| ((a[2] >> 4)..=(b[2] >> 4)).all(|z| c.server.is_loaded([x << 4, 0, z << 4])))
    })
}

pub fn clone(c: &mut Ctx) -> R {
    let lits = c.lits();
    let masked = lits.contains(&"masked");
    let filtered = lits.contains(&"filtered");
    let moving = lits.contains(&"move");
    let force = lits.contains(&"force");
    let filter = if filtered {
        Some(BlockPred::parse(c.arg("filter").unwrap_or(""))?)
    } else {
        None
    };
    // Each corner resolves its dimension first.
    let from_dim = dimension(c, "sourceDimension")?;
    let a = corner(c, &from_dim, "begin")?;
    let b = corner(c, &from_dim, "end")?;
    let to_dim = dimension(c, "targetDimension")?;
    let dest = corner(c, &to_dim, "destination")?;
    let min = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
    let max = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
    let span = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    let dmax = [dest[0] + span[0], dest[1] + span[1], dest[2] + span[2]];
    let overlap = (0..3).all(|i| min[i] <= dmax[i] && dest[i] <= max[i]);
    if overlap && !force && !moving && from_dim == to_dim {
        return Err(err("commands.clone.overlap"));
    }
    let area = (span[0] + 1) as i64 * (span[1] + 1) as i64 * (span[2] + 1) as i64;
    let limit = c
        .server
        .cmd()
        .rules
        .int(crate::rules::id::MAX_BLOCK_MODIFICATIONS);
    if area > i64::from(limit) {
        return Err(tr("commands.clone.toobig", vec![num(limit), num(area)]).into());
    }
    if !has_chunks(c, &from_dim, a, b) || !has_chunks(c, &to_dim, dest, dmax) {
        return Err(err("argument.pos.unloaded"));
    }
    let strict = lits.contains(&"strict");
    let (full, with_data, other, cleared) = in_dim(c, &from_dim, |c| {
        let (mut full, mut with_data, mut other) = (Vec::new(), Vec::new(), Vec::new());
        let mut cleared = std::collections::VecDeque::new();
        for z in min[2]..=max[2] {
            for y in min[1]..=max[1] {
                for x in min[0]..=max[0] {
                    let sp = [x, y, z];
                    let Some(state) = c.server.block(sp) else {
                        continue;
                    };
                    let keep = if masked {
                        !magnetite_data::blocks::is_air_state(state)
                    } else if let Some(f) = &filter {
                        block_matches(&*c.server, f, sp)
                    } else {
                        true
                    };
                    if keep {
                        let dp = [
                            x - min[0] + dest[0],
                            y - min[1] + dest[1],
                            z - min[2] + dest[2],
                        ];
                        // Full blocks go first so the others find their support.
                        if let Some(tag) = c.server.block_entity_nbt(sp) {
                            with_data.push((dp, state, Some(tag)));
                            cleared.push_back(sp);
                        } else if magnetite_data::blocks::is_solid_render(state)
                            || full_collision(state)
                        {
                            full.push((dp, state, None));
                            cleared.push_back(sp);
                        } else {
                            other.push((dp, state, None));
                            cleared.push_front(sp);
                        }
                    }
                }
            }
        }
        (full, with_data, other, cleared)
    });
    let quiet = CLIENTS | STRICT;
    let write = if strict { quiet } else { CLIENTS };
    let barrier = magnetite_data::blocks::default_state("minecraft:barrier").unwrap_or(0);
    let olds: Vec<u32> = in_dim(c, &to_dim, |c| {
        let all = full.iter().chain(&with_data).chain(&other);
        all.map(|(p, ..)| c.server.block(*p).unwrap_or(0)).collect()
    });
    if moving {
        in_dim(c, &from_dim, |c| {
            for p in &cleared {
                c.server.write_block(*p, barrier, quiet);
            }
            let clear = if strict { quiet } else { CLIENTS | NEIGHBOURS };
            for p in &cleared {
                c.server.write_block(*p, 0, clear);
            }
        });
    }
    let count = in_dim(c, &to_dim, |c| {
        let copies: Vec<_> = full.iter().chain(&with_data).chain(&other).collect();
        for (p, ..) in copies.iter().rev() {
            c.server.write_block(*p, barrier, quiet);
        }
        let mut count = 0;
        for (p, state, _) in &copies {
            count += i32::from(c.server.write_block(*p, *state, write));
        }
        for (p, state, tag) in &with_data {
            if let Some(tag) = tag {
                crate::vanilla::apply_block_nbt(&mut *c.server, *p, tag);
            }
            c.server.write_block(*p, *state, write);
        }
        if !strict {
            for ((p, ..), old) in copies.iter().zip(&olds).rev() {
                c.server.block_placed(*p, *old);
            }
        }
        count
    });
    if count == 0 {
        return Err(err("commands.clone.failed"));
    }
    c.ok(tr("commands.clone.success", vec![num(count)]), true);
    Ok(count)
}
