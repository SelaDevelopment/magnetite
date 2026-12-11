use crate::dispatch::{CommandError, Ctx};
use crate::lang::text;
use crate::util::{err, failed};
use magnetite_nbt::Tag;

type R = Result<i32, CommandError>;

pub fn dialog(c: &mut Ctx) -> R {
    use magnetite_protocol::packets::play::{ClearDialogPlay, ShowDialogPlay};
    use magnetite_protocol::types::Holder;
    let targets = c.targets("targets", true, false)?;
    if c.has("clear") {
        for t in &targets {
            c.server.cmd_mut().out.send(t.uuid, &ClearDialogPlay);
        }
        return Ok(targets.len() as i32);
    }
    let raw = c.arg("dialog").unwrap_or("").to_owned();
    let holder: Holder<Tag> = if raw.starts_with('{') {
        Holder::Direct(crate::snbt::parse(&raw).map_err(|_| err("argument.nbt.invalid"))?)
    } else {
        let id = crate::state::normalize(&raw);
        match magnetite_data::network::registry("minecraft:dialog").and_then(|r| r.id_of(&id)) {
            Some(n) => Holder::Reference(n as i32),
            None => {
                let short = id.strip_prefix("minecraft:").unwrap_or(&id);
                let json = c
                    .server
                    .cmd()
                    .library
                    .json
                    .get("dialog")
                    .and_then(|m| m.get(&id))
                    .cloned()
                    .or_else(|| magnetite_data::files::data_json(&format!("dialog/{short}.json")));
                match json {
                    Some(j) => Holder::Direct(crate::util::json_to_nbt(&j)),
                    None => return Err(failed("argument.dialog.unknown", text(&id))),
                }
            }
        }
    };
    for t in &targets {
        c.server.cmd_mut().out.send(
            t.uuid,
            &ShowDialogPlay {
                dialog: holder.clone(),
            },
        );
    }
    Ok(targets.len() as i32)
}
