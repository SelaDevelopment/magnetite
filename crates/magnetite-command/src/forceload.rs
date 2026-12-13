use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{err, num};
use crate::worldborder::coord;

type R = Result<i32, CommandError>;

// Most chunks one command may change.
const LIMIT: i64 = 256;

fn column(c: &Ctx, arg: &str) -> Result<[i32; 2], CommandError> {
    let cs = crate::args::coords(arg, 2)?;
    Ok([
        coord(cs[0], c.source.pos[0]).floor() as i32,
        coord(cs[1], c.source.pos[2]).floor() as i32,
    ])
}

fn chunk_of(column: [i32; 2]) -> [i32; 2] {
    column.map(|v| v >> 4)
}

fn cname(p: [i32; 2]) -> String {
    format!("[{}, {}]", p[0], p[1])
}

/// The forceload command, which works on the dimension of its source like vanilla.
pub fn forceload(c: &mut Ctx) -> R {
    let lits = c.lits();
    let dim = text(c.server.current_dimension());
    match lits.get(1).copied().unwrap_or("") {
        "query" => {
            if let Some(a) = c.arg("pos") {
                let p = chunk_of(column(c, a)?);
                let args = vec![text(cname(p)), dim];
                if !c.server.cmd().forceloaded.contains(&p) {
                    return Err(tr("commands.forceload.query.failure", args).into());
                }
                c.ok(tr("commands.forceload.query.success", args), false);
                return Ok(1);
            }
            let mut list: Vec<[i32; 2]> = c.server.cmd().forceloaded.iter().copied().collect();
            // Vanilla lists them by their packed position, z before x without its sign.
            list.sort_by_key(|p| (p[1], p[0] as u32));
            let names = list.iter().map(|p| cname(*p)).collect::<Vec<_>>();
            let names = text(names.join(", "));
            match list.len() {
                0 => c.fail(tr("commands.forceload.added.none", vec![dim])),
                1 => c.ok(
                    tr("commands.forceload.list.single", vec![dim, names]),
                    false,
                ),
                n => c.ok(
                    tr("commands.forceload.list.multiple", vec![num(n), dim, names]),
                    false,
                ),
            }
            Ok(list.len() as i32)
        }
        "remove" if c.has("all") => {
            c.server.cmd_mut().forceloaded.clear();
            c.server.forceload_changed();
            c.ok(tr("commands.forceload.removed.all", vec![dim]), true);
            Ok(0)
        }
        sub => {
            let from = column(c, c.arg("from").unwrap_or(""))?;
            let to = match c.arg("to") {
                Some(t) => column(c, t)?,
                None => from,
            };
            let inside = |v: &i32| (-30_000_000..30_000_000).contains(v);
            if !from.iter().chain(&to).all(inside) {
                return Err(err("argument.pos.outofworld"));
            }
            let (from, to) = (chunk_of(from), chunk_of(to));
            let min = [from[0].min(to[0]), from[1].min(to[1])];
            let max = [from[0].max(to[0]), from[1].max(to[1])];
            let count = i64::from(max[0] - min[0] + 1) * i64::from(max[1] - min[1] + 1);
            if count > LIMIT {
                return Err(tr("commands.forceload.toobig", vec![num(LIMIT), num(count)]).into());
            }
            let add = sub == "add";
            let set = &mut c.server.cmd_mut().forceloaded;
            let changed: Vec<[i32; 2]> = (min[0]..=max[0])
                .flat_map(|x| (min[1]..=max[1]).map(move |z| [x, z]))
                .filter(|p| if add { set.insert(*p) } else { set.remove(p) })
                .collect();
            let base = if add { "added" } else { "removed" };
            if changed.is_empty() {
                return Err(err(&format!("commands.forceload.{base}.failure")));
            }
            c.server.forceload_changed();
            let msg = match changed[..] {
                [one] => tr(
                    &format!("commands.forceload.{base}.single"),
                    vec![text(cname(one)), dim],
                ),
                _ => tr(
                    &format!("commands.forceload.{base}.multiple"),
                    vec![num(changed.len()), dim, text(cname(min)), text(cname(max))],
                ),
            };
            c.ok(msg, true);
            Ok(changed.len() as i32)
        }
    }
}
