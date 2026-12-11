// Sign editing, opening the editor and applying the edited text.

use super::player::{self, bpos, me, pos_of};
use crate::packets::PlayerCtx;
use magnetite_block::{Level, Pos};
use magnetite_data::block_data;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{OpenSignEditor, SignUpdate};

/// Opens the sign editor for a side of a sign, the client needs the block first.
pub(super) fn open_editor(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos, front: bool) {
    {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        let waxed = level
            .block_entity(pos)
            .and_then(|be| be.data.get("is_waxed"))
            .and_then(Tag::as_i64)
            .unwrap_or(0)
            != 0;
        if waxed {
            return;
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
    let mut typed: Vec<String> = pkt.lines.iter().map(|l| strip_formatting(l)).collect();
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

// Removes section sign formatting codes like ChatFormatting stripFormatting.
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
