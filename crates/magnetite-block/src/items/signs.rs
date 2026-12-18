// Dyes, ink and honeycomb on signs.

use super::consume_held;
use crate::behaviour::{UseAction, UseContext, UseResult};
use crate::blocks::{EDIT_RANGE, SIGN_EDITOR, sign_written};
use crate::level::{Dir, Level, Pos};
use crate::state;
use magnetite_entity::item_info::{DYES, dye};
use magnetite_nbt::{Compound, Tag};

/// Rotation of a sign front in degrees.
pub fn front_yaw(s: u32) -> f32 {
    if state::has(s, "rotation") {
        return state::int(s, "rotation") as f32 * 22.5;
    }
    let facing = state::prop(s, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::South);
    let dir = if magnetite_data::block_data::is_a(s, "WallHangingSignBlock") {
        facing.clockwise()
    } else {
        facing
    };
    match dir {
        Dir::South => 0.0,
        Dir::West => 90.0,
        Dir::North => 180.0,
        _ => 270.0,
    }
}

/// True when a player at a position faces the front of the sign.
pub fn facing_front(s: u32, pos: Pos, player_x: f64, player_z: f64) -> bool {
    let xd = player_x - (pos[0] as f64 + 0.5);
    let zd = player_z - (pos[2] as f64 + 0.5);
    let player_yaw = (zd.atan2(xd) * 57.295_776_f64) as f32 - 90.0;
    let diff = (player_yaw - front_yaw(s) + 180.0).rem_euclid(360.0) - 180.0;
    diff.abs() <= 90.0
}

fn text_mut<'a>(data: &'a mut Compound, key: &str) -> &'a mut Compound {
    let entry = data.entry(key.to_owned()).or_insert_with(|| {
        let mut c = Compound::new();
        c.insert(
            "messages".into(),
            Tag::List((0..4).map(|_| Tag::String(String::new())).collect()),
        );
        c.insert("color".into(), Tag::String("black".into()));
        c.insert("has_glowing_text".into(), Tag::Byte(0));
        Tag::Compound(c)
    });
    if !matches!(entry, Tag::Compound(_)) {
        *entry = Tag::Compound(Compound::new());
    }
    match entry {
        Tag::Compound(c) => c,
        _ => unreachable!(),
    }
}

// True while somebody else near the sign edits it.
fn taken(level: &dyn Level, data: &Compound, pos: Pos, me: i32) -> bool {
    let editor = data.get(SIGN_EDITOR).and_then(Tag::as_i64);
    let Some(other) = editor.map(|v| v as i32).filter(|id| *id != me) else {
        return false;
    };
    level.player_facts(other).is_some_and(|f| {
        let away: f64 = (0..3).map(|i| (f.eye[i] - f64::from(pos[i])).powi(2)).sum();
        away < EDIT_RANGE * EDIT_RANGE
    })
}

pub(super) fn apply(level: &mut dyn Level, s: u32, pos: Pos, ctx: &mut UseContext) -> UseResult {
    let Some(info) = magnetite_data::item_components::info(ctx.item.item) else {
        return UseResult::Pass;
    };
    let class = info.class.as_str();
    if !matches!(
        class,
        "DyeItem" | "GlowInkSacItem" | "InkSacItem" | "HoneycombItem"
    ) {
        return UseResult::Pass;
    }
    let Some(be) = level.block_entity(pos) else {
        return UseResult::Pass;
    };
    let waxed = be.data.get("is_waxed").and_then(Tag::as_i64).unwrap_or(0) != 0;
    let front = facing_front(s, pos, ctx.eye[0], ctx.eye[2]);
    let blank = class != "HoneycombItem" && !sign_written(&be.data, front);
    if waxed || blank || !ctx.may_build || taken(level, &be.data, pos, ctx.player) {
        return UseResult::TryEmptyHand;
    }
    let key = if front { "front_text" } else { "back_text" };
    let (sound, ok) = match class {
        "DyeItem" => {
            let Some(color) = dye(&ctx.item).map(|c| DYES[usize::from(c)].to_owned()) else {
                return UseResult::TryEmptyHand;
            };
            let Some(be) = level.block_entity_mut(pos) else {
                return UseResult::Pass;
            };
            let text = text_mut(&mut be.data, key);
            let same = text.get("color").and_then(Tag::as_str) == Some(color.as_str());
            if !same {
                text.insert("color".into(), Tag::String(color));
            }
            ("minecraft:item.dye.use", !same)
        }
        "GlowInkSacItem" | "InkSacItem" => {
            let want = class == "GlowInkSacItem";
            let Some(be) = level.block_entity_mut(pos) else {
                return UseResult::Pass;
            };
            let text = text_mut(&mut be.data, key);
            let have = text
                .get("has_glowing_text")
                .and_then(Tag::as_i64)
                .unwrap_or(0)
                != 0;
            if have != want {
                text.insert("has_glowing_text".into(), Tag::Byte(want as i8));
            }
            (
                if want {
                    "minecraft:item.glow_ink_sac.use"
                } else {
                    "minecraft:item.ink_sac.use"
                },
                have != want,
            )
        }
        _ => {
            let Some(be) = level.block_entity_mut(pos) else {
                return UseResult::Pass;
            };
            be.data.insert("is_waxed".into(), Tag::Byte(1));
            level.level_event(3003, pos, 0);
            ("minecraft:item.honeycomb.wax_on", true)
        }
    };
    if !ok {
        return UseResult::TryEmptyHand;
    }
    level.sound(
        [
            pos[0] as f64 + 0.5,
            pos[1] as f64 + 0.5,
            pos[2] as f64 + 0.5,
        ],
        sound,
        1.0,
        1.0,
    );
    crate::game_event(
        level,
        crate::GameEvent::BlockChange,
        pos,
        Some(ctx.player),
        Some(s),
    );
    let data = level.block_entity(pos).map(|be| &be.data);
    if data.is_some_and(|d| !crate::blocks::sign_clicks(d, front).is_empty()) {
        ctx.actions.push(UseAction::ClickSign { pos, front });
    }
    consume_held(ctx, 1);
    UseResult::Success
}
