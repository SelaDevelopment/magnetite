use crate::dispatch::{CommandError, Ctx};

type R = Result<i32, CommandError>;

pub fn swing(c: &mut Ctx) -> R {
    let targets = if c.arg("targets").is_some() {
        c.targets("targets", false, false)?
    } else {
        vec![c.player()?]
    };
    let off = c.has("offhand");
    for t in &targets {
        c.server.swing(t.id, off);
    }
    Ok(targets.len() as i32)
}
