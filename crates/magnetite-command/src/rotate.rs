use crate::dispatch::{CommandError, Ctx};
use crate::lang::tr;
use crate::util::num;

type R = Result<i32, CommandError>;

pub fn rotate(c: &mut Ctx) -> R {
    let targets = c.targets("target", false, false)?;
    let rot = match c.arg("rotation") {
        Some(r) => Some(crate::args::rotation(r, c.source.rot)?),
        None => None,
    };
    for t in &targets {
        let r = match rot {
            Some(r) => r,
            None => {
                let to = c
                    .arg("facingLocation")
                    .map(|p| crate::args::position(p, c.source.pos, c.source.rot, true))
                    .transpose()?
                    .unwrap_or(c.source.pos);
                crate::exec::facing(t.pos, to)
            }
        };
        c.server.teleport(t.id, t.pos, Some(r));
    }
    let who = if targets.len() == 1 {
        crate::lang::text(&targets[0].name)
    } else {
        num(targets.len())
    };
    c.ok(tr("commands.rotate.success", vec![who]), true);
    Ok(targets.len() as i32)
}
