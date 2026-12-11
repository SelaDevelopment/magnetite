use crate::dispatch::{CommandError, Ctx};
use crate::lang::tr;
use crate::util::{err, num};

type R = Result<i32, CommandError>;

pub fn fillbiome(c: &mut Ctx) -> R {
    let (a, b) = (c.loaded_pos("from")?, c.loaded_pos("to")?);
    let q = |v: i32| (v >> 2) << 2;
    let (a, b) = ([q(a[0]), q(a[1]), q(a[2])], [q(b[0]), q(b[1]), q(b[2])]);
    let min = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
    let max = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
    let volume: i64 = (0..3).map(|i| i64::from(max[i] - min[i] + 1)).product();
    let limit = c
        .server
        .cmd()
        .rules
        .int(crate::rules::id::MAX_BLOCK_MODIFICATIONS);
    if volume > i64::from(limit) {
        return Err(tr("commands.fillbiome.toobig", vec![num(limit), num(volume)]).into());
    }
    for p in [min, max] {
        if !c.server.is_loaded(p) {
            return Err(err("argument.pos.unloaded"));
        }
    }
    let biome = crate::state::normalize(c.arg("biome").unwrap_or(""));
    let filter = c.arg("filter").map(|f| {
        if f.starts_with('#') {
            f.to_owned()
        } else {
            crate::state::normalize(f)
        }
    });
    match c.server.fill_biome(min, max, &biome, filter.as_deref()) {
        Ok(n) => {
            c.ok(
                tr(
                    "commands.fillbiome.success.count",
                    vec![
                        num(n),
                        num(min[0]),
                        num(min[1]),
                        num(min[2]),
                        num(max[0]),
                        num(max[1]),
                        num(max[2]),
                    ],
                ),
                true,
            );
            Ok(n)
        }
        Err(key) => Err(err(key)),
    }
}
