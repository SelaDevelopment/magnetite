use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::err;

type R = Result<i32, CommandError>;

pub fn teammsg(c: &mut Ctx) -> R {
    let me = c
        .source
        .player
        .ok_or_else(|| err("permissions.requires.entity"))?;
    let all = c.server.players();
    let sender = all
        .iter()
        .find(|p| p.id == me)
        .cloned()
        .ok_or_else(|| err("permissions.requires.entity"))?;
    let board = &c.server.cmd().scoreboard;
    let Some(team) = board.team_of(&sender.name).cloned() else {
        return Err(err("commands.teammsg.failed.noteam"));
    };
    let message = c.arg("message").unwrap_or("").to_owned();
    let n = all
        .iter()
        .filter(|p| team.players.contains(&p.name))
        .count();
    for p in all.iter().filter(|p| team.players.contains(&p.name)) {
        let key = if p.id == me {
            "chat.type.team.sent"
        } else {
            "chat.type.team.text"
        };
        let m = tr(
            key,
            vec![team.formatted(), text(&sender.name), text(&message)],
        );
        c.server.tell(p.id, m);
    }
    Ok(n as i32)
}
