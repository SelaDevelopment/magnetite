// Sign editing, opening the editor and applying the edited text.

use super::player::{self, bpos, me, pos_of};
use crate::packets::PlayerCtx;
use magnetite_block::blocks::{sign_clicks, sign_editable};
use magnetite_block::{Level, Pos};
use magnetite_command::GameMode;
use magnetite_data::block_data;
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{OpenSignEditor, SignUpdate, SystemChat};
use magnetite_text::{Component, NamedColor};

/// How far from a sign its editor may stand.
const EDIT_RANGE: f64 = 8.5;

/// The player who edits a sign.
pub(crate) const EDITOR: &str = "mm_editor";

// The block entity data of a sign.
fn data_of(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos) -> Option<Compound> {
    let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
    level.block_entity(pos).map(|be| be.data.clone())
}

// True while another player near the sign edits it.
fn taken(ctx: &PlayerCtx<'_, '_, '_>, data: &Compound, pos: Pos) -> bool {
    let Some(other) = data.get(EDITOR).and_then(Tag::as_i64).map(|v| v as i32) else {
        return false;
    };
    let Some(at) = ctx.shared.entities.published(other).map(|p| p.read()) else {
        return false;
    };
    let [x, y, z] = pos.map(f64::from);
    let away = (at.x - x).powi(2) + (at.y - y).powi(2) + (at.z - z).powi(2);
    other != ctx.id && away < EDIT_RANGE * EDIT_RANGE
}

/// A player places or clicks a sign to edit it.
pub(super) fn player_edits(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos, front: bool, placed: bool) {
    let Some(data) = data_of(ctx, pos) else {
        return;
    };
    if placed {
        if sign_editable(&data, front) {
            open_editor(ctx, pos, front, "PLACE");
        }
        return;
    }
    let mode = me(ctx.player).map(|m| m.mode);
    let builds = matches!(mode, Some(GameMode::Survival | GameMode::Creative));
    if builds && !taken(ctx, &data, pos) {
        open_editor(ctx, pos, front, "INTERACT");
    }
}

/// Runs the click actions of a sign side.
pub(super) fn click(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos, front: bool) {
    let Some(data) = data_of(ctx, pos) else {
        return;
    };
    let flag = data.get("allow_op_features").and_then(Tag::as_i64);
    if flag.unwrap_or(0) == 0 {
        if let Some(p) = ctx.player.player() {
            p.link.send(&SystemChat {
                message: Component::translate("sign.click_actions_disabled", vec![])
                    .color(NamedColor::Red),
                overlay: true,
            });
        }
        return;
    }
    for event in sign_clicks(&data, front) {
        let text = |key: &str| event.get(key).and_then(Tag::as_str);
        if let Some(command) = text("command") {
            if let Some(line) = sign_command(ctx.id, pos, front, command) {
                let run = (ctx.id, pos, line);
                ctx.out.blocks.sign_commands.push(run);
            }
        } else if let Some(dialog) = event.get("dialog") {
            let dialog = match dialog {
                Tag::String(id) => id.clone(),
                inline => inline.to_string(),
            };
            let run = (ctx.id, pos, format!("dialog show @s {dialog}"));
            ctx.out.blocks.sign_commands.push(run);
        } else if let Some(id) = text("id") {
            crate::admin::custom_click(ctx.id, id, event.get("payload"));
        }
    }
}

// Asks plugins about the command of a clicked sign. None when cancelled.
fn sign_command(player: i32, pos: Pos, front: bool, command: &str) -> Option<String> {
    let bare = |line: &str| line.strip_prefix('/').unwrap_or(line).to_owned();
    let line = format!("/{}", bare(command));
    let Some(mut a) = hooks::fire(ids::SIGN_COMMAND, |p| {
        p.int(player).pos(pos).int(i32::from(front)).str(&line);
    }) else {
        return Some(bare(command));
    };
    (!a.cancelled()).then(|| bare(&a.str().unwrap_or(line)))
}

/// Opens the sign editor for a side of a sign.
pub(super) fn open_editor(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos, front: bool, cause: &str) {
    let refused = hooks::cancelled(ids::SIGN_OPEN, |p| {
        p.int(ctx.id).pos(pos).int(i32::from(front)).str(cause);
    });
    if refused {
        return;
    }
    {
        let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        let waxed = level
            .block_entity(pos)
            .and_then(|be| be.data.get("is_waxed"))
            .and_then(Tag::as_i64)
            .unwrap_or(0)
            != 0;
        if waxed {
            return;
        }
        if let Some(be) = level.block_entity_quiet(pos) {
            be.data.insert(EDITOR.into(), Tag::Int(ctx.id));
        }
        player::send_block(ctx.player, &level, pos);
    }
    let Some(p) = ctx.player.player_mut() else {
        return;
    };
    p.actions.sign = Some(pos);
    p.link.send(&OpenSignEditor {
        pos: bpos(pos),
        side: front as i32,
    });
}

// Message tag keeping the style of the old line when it had one.
fn line_tag(old: Option<&Tag>, text: &str) -> Tag {
    if let Some(Tag::Compound(c)) = old {
        let mut n: Compound = c.clone();
        n.shift_remove("extra");
        n.insert("text".into(), Tag::String(text.to_owned()));
        return Tag::Compound(n);
    }
    Tag::String(text.to_owned())
}

/// Applies the lines a player typed into a sign they were editing.
pub(super) fn update(ctx: &mut PlayerCtx<'_, '_, '_>, body: &[u8]) {
    let Ok(pkt) = SignUpdate::decode(&mut &body[..]) else {
        return;
    };
    let pos = pos_of(pkt.pos);
    let Some(m) = me(ctx.player) else {
        return;
    };
    let mut typed: Vec<String> = pkt.lines.iter().map(|l| strip_formatting(l)).collect();
    let refused = hooks::cancelled(ids::UNCHECKED_SIGN, |p| {
        p.int(ctx.id).pos(pos).int(i32::from(pkt.side == 1));
        for line in &typed {
            p.str(line);
        }
    });
    if refused {
        return;
    }
    let editing = ctx.player.player().and_then(|p| p.actions.sign);
    if editing != Some(pos) || !m.in_reach(pos, 4.0) {
        return;
    }
    if let Some(p) = ctx.player.player_mut() {
        p.actions.sign = None;
    }
    let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
    let state = level.block(pos);
    if !block_data::is_a(state, "SignBlock") {
        return;
    }
    if let Some(be) = level.block_entity_quiet(pos) {
        be.data.shift_remove(EDITOR);
    }
    match crate::plugin_events::sign_change(ctx.id, pos, pkt.side == 1, &typed) {
        Err(()) => {
            player::send_block(ctx.player, &level, pos);
            return;
        }
        Ok(Some(lines)) => typed = lines,
        Ok(None) => {}
    }
    let Some(be) = level.block_entity_mut(pos) else {
        return;
    };
    if be.data.get("is_waxed").and_then(Tag::as_i64).unwrap_or(0) != 0 {
        return;
    }
    let key = if pkt.side == 1 {
        "front_text"
    } else {
        "back_text"
    };
    let entry = be.data.entry(key.to_owned()).or_insert_with(|| {
        let mut c = Compound::new();
        c.insert("color".into(), Tag::String("black".into()));
        c.insert("has_glowing_text".into(), Tag::Byte(0));
        Tag::Compound(c)
    });
    let Tag::Compound(text) = entry else {
        return;
    };
    let old: Vec<Tag> = match text.get("messages") {
        Some(Tag::List(l)) => l.clone(),
        _ => Vec::new(),
    };
    let lines: Vec<Tag> = typed
        .iter()
        .enumerate()
        .map(|(i, clean)| line_tag(old.get(i), clean))
        .collect();
    text.insert("messages".into(), Tag::List(lines));
    player::send_block(ctx.player, &level, pos);
}

// Removes section sign formatting codes.
fn strip_formatting(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\u{a7}' {
            it.next();
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
#[path = "sign_tests.rs"]
mod tests;
