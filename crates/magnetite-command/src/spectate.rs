use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{err, failed};

type R = Result<i32, CommandError>;

pub fn spectate(c: &mut Ctx) -> R {
    // Vanilla resolves the target before the player.
    let target = match c.arg("target") {
        Some(_) => Some(c.targets("target", false, true)?.remove(0)),
        None => None,
    };
    let player = if c.arg("player").is_some() {
        c.targets("player", true, true)?.remove(0)
    } else {
        c.player()?
    };
    if target.as_ref().is_some_and(|t| t.id == player.id) {
        return Err(err("commands.spectate.self"));
    }
    if player.game_mode != Some(crate::args::GameMode::Spectator) {
        return Err(failed(
            "commands.spectate.not_spectator",
            text(&player.name),
        ));
    }
    if let Some(t) = &target
        && magnetite_data::entities::by_name(&t.kind).is_some_and(|k| k.client_tracking_range == 0)
    {
        return Err(failed("commands.spectate.cannot_spectate", text(&t.name)));
    }
    if !c.server.spectate(player.id, target.as_ref().map(|t| t.id)) {
        return Err(err("argument.entity.notfound.entity"));
    }
    match &target {
        None => c.ok(tr("commands.spectate.success.stopped", vec![]), false),
        Some(t) => c.ok(
            tr("commands.spectate.success.started", vec![text(&t.name)]),
            false,
        ),
    }
    Ok(1)
}
