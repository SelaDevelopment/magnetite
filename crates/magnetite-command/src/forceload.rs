use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{err, join, num};
use crate::worldborder::coord;

type R = Result<i32, CommandError>;

fn chunk_of(c: &Ctx, arg: &str) -> Result<[i32; 2], CommandError> {
    let cs = crate::args::coords(arg, 2)?;
    let x = coord(cs[0], c.source.pos[0]).floor() as i32;
    let z = coord(cs[1], c.source.pos[2]).floor() as i32;
    Ok([x >> 4, z >> 4])
}

fn cname(p: [i32; 2]) -> String {
    format!("[{}, {}]", p[0], p[1])
}

pub fn forceload(c: &mut Ctx) -> R {
    let lits = c.lits();
    match lits.get(1).copied().unwrap_or("") {
        "query" => {
            if let Some(a) = c.arg("pos") {
                let p = chunk_of(c, a)?;
                let forced = c.server.cmd().forceloaded.contains(&p);
                let key = if forced {
                    "commands.forceload.query.success"
                } else {
                    "commands.forceload.query.failure"
                };
                c.ok(tr(key, vec![text(cname(p))]), false);
                return if forced {
                    Ok(1)
                } else {
                    Err(tr(key, vec![text(cname(p))]).into())
                };
            }
            let list: Vec<[i32; 2]> = c.server.cmd().forceloaded.iter().copied().collect();
            if list.is_empty() {
                return Err(err("commands.forceload.added.none"));
            }
            let names = join(list.iter().map(|p| text(cname(*p))).collect());
            c.ok(
                tr(
                    "commands.forceload.list.multiple",
                    vec![num(list.len()), names],
                ),
                false,
            );
            Ok(list.len() as i32)
        }
        "remove" if c.has("all") => {
            if c.server.cmd().forceloaded.is_empty() {
                return Err(err("commands.forceload.added.none"));
            }
            c.server.cmd_mut().forceloaded.clear();
            c.server.forceload_changed();
            c.ok(tr("commands.forceload.removed.all", vec![]), true);
            Ok(0)
        }
        sub => {
            let from = chunk_of(c, c.arg("from").unwrap_or(""))?;
            let to = match c.arg("to") {
                Some(t) => chunk_of(c, t)?,
                None => from,
            };
            let (x0, x1) = (from[0].min(to[0]), from[0].max(to[0]));
            let (z0, z1) = (from[1].min(to[1]), from[1].max(to[1]));
            let count = (x1 - x0 + 1) as i64 * (z1 - z0 + 1) as i64;
            if count > 256 {
                return Err(tr("commands.forceload.toobig", vec![num(256), num(count)]).into());
            }
            let add = sub == "add";
            let mut changed = 0;
            for x in x0..=x1 {
                for z in z0..=z1 {
                    let set = &mut c.server.cmd_mut().forceloaded;
                    let did = if add {
                        set.insert([x, z])
                    } else {
                        set.remove(&[x, z])
                    };
                    if did {
                        changed += 1;
                    }
                }
            }
            if changed == 0 {
                return Err(err(if add {
                    "commands.forceload.added.failure"
                } else {
                    "commands.forceload.removed.failure"
                }));
            }
            c.server.forceload_changed();
            let base = if add { "added" } else { "removed" };
            if changed == 1 {
                c.ok(
                    tr(
                        &format!("commands.forceload.{base}.single"),
                        vec![text(cname([x0, z0]))],
                    ),
                    true,
                );
            } else {
                c.ok(
                    tr(
                        &format!("commands.forceload.{base}.multiple"),
                        vec![num(changed), text(cname([x0, z0])), text(cname([x1, z1]))],
                    ),
                    true,
                );
            }
            Ok(changed)
        }
    }
}
