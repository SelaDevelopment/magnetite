use crate::dispatch::{CommandError, Ctx};
use crate::lang::tr;

type R = Result<i32, CommandError>;

pub fn reload(c: &mut Ctx) -> R {
    c.server.reload_datapacks();
    c.ok(tr("commands.reload.success", vec![]), true);
    Ok(0)
}
