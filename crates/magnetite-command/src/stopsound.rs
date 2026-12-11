use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::playsound::source_id;
use magnetite_protocol::packets::play::StopSound;

type R = Result<i32, CommandError>;

pub fn stopsound(c: &mut Ctx) -> R {
    let targets = c.targets("targets", true, false)?;
    let lit = c.lits().get(1).copied();
    let source = match lit {
        Some("*") | None => None,
        Some(s) => source_id(s),
    };
    let sound = c.arg("sound").map(crate::state::normalize);
    let packet = StopSound {
        source,
        name: sound.clone(),
    };
    for t in &targets {
        c.server.cmd_mut().out.send(t.uuid, &packet);
    }
    let name = lit.filter(|s| *s != "*");
    match (name, &sound) {
        (Some(s), Some(id)) => c.ok(
            tr(
                "commands.stopsound.success.source.sound",
                vec![text(id), text(s)],
            ),
            true,
        ),
        (Some(s), None) => c.ok(
            tr("commands.stopsound.success.source.any", vec![text(s)]),
            true,
        ),
        (None, Some(id)) => c.ok(
            tr(
                "commands.stopsound.success.sourceless.sound",
                vec![text(id)],
            ),
            true,
        ),
        (None, None) => c.ok(
            tr("commands.stopsound.success.sourceless.any", vec![]),
            true,
        ),
    }
    Ok(targets.len() as i32)
}
