use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};

type R = Result<i32, CommandError>;

pub fn stopwatch(c: &mut Ctx) -> R {
    let lits = c.lits();
    let id = crate::state::normalize(c.arg("id").unwrap_or(""));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let exists = c.server.cmd().stopwatches.contains_key(&id);
    match lits.get(1).copied().unwrap_or("") {
        "create" => {
            if exists {
                return Err(tr("commands.stopwatch.create.failed", vec![text(&id)]).into());
            }
            c.server.cmd_mut().stopwatches.insert(id.clone(), now);
            c.ok(
                tr("commands.stopwatch.create.success", vec![text(&id)]),
                true,
            );
            Ok(1)
        }
        _ if !exists => Err(tr("commands.stopwatch.does_not_exist", vec![text(&id)]).into()),
        "query" => {
            let start = c.server.cmd().stopwatches[&id];
            let secs = (now - start) as f64 / 1000.0;
            c.ok(
                tr(
                    "commands.stopwatch.query",
                    vec![text(&id), text(format!("{secs:.3}"))],
                ),
                false,
            );
            Ok((secs * 1000.0) as i32)
        }
        "restart" => {
            let start = c.server.cmd().stopwatches[&id];
            c.server.cmd_mut().stopwatches.insert(id.clone(), now);
            c.ok(
                tr("commands.stopwatch.restart.success", vec![text(&id)]),
                true,
            );
            Ok(((now - start) / 1000) as i32)
        }
        _ => {
            c.server.cmd_mut().stopwatches.remove(&id);
            c.ok(
                tr("commands.stopwatch.remove.success", vec![text(&id)]),
                true,
            );
            Ok(1)
        }
    }
}
