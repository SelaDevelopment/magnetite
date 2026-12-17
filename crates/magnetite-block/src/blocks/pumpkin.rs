// Pumpkins that shears carve.

use super::util::with_dir;
use crate::behaviour::{Behaviour, UseContext, UseResult};
use crate::level::{Dir, Level, Pos, center, flags};
use crate::loot::{LootParams, roll_path};
use crate::state::default_of;
use magnetite_entity::item_to_nbt;
use magnetite_inventory::stack::item_name;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;

/// A pumpkin without a face.
pub struct Pumpkin;

// Seeds fly out of the carved side.
fn throw_seeds(level: &mut dyn Level, pos: Pos, side: Dir, seeds: &ItemStack) {
    let [dx, _, dz] = side.step().map(f64::from);
    let at = [
        f64::from(pos[0]) + 0.5 + dx * 0.65,
        f64::from(pos[1]) + 0.1,
        f64::from(pos[2]) + 0.5 + dz * 0.65,
    ];
    let x = 0.05 * dx + level.next_double() * 0.02;
    let z = 0.05 * dz + level.next_double() * 0.02;
    let motion = [x, 0.05, z].map(Tag::Double).to_vec();
    let mut data = Compound::new();
    data.insert("Item".into(), Tag::Compound(item_to_nbt(seeds)));
    data.insert("Motion".into(), Tag::List(motion));
    level.spawn_entity("minecraft:item", at, data);
}

impl Behaviour for Pumpkin {
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if item_name(ctx.item.item) != "minecraft:shears" {
            return UseResult::TryEmptyHand;
        }
        let side = if ctx.face.is_horizontal() {
            ctx.face
        } else {
            Dir::from_yaw(ctx.yaw).opposite()
        };
        let params = LootParams {
            tool: Some(&ctx.item),
            interacting: Some(ctx.player),
            ..Default::default()
        };
        let drops = roll_path(level, "loot_table/carve/pumpkin.json", state, pos, &params);
        let asked = crate::asks::shear_block(ctx.player, pos, &ctx.item, ctx.hand, drops);
        let Some(drops) = asked else {
            return UseResult::Pass;
        };
        for seeds in &drops {
            throw_seeds(level, pos, side, seeds);
        }
        level.sound(center(pos), "minecraft:block.pumpkin.carve", 1.0, 1.0);
        let carved = with_dir(default_of("minecraft:carved_pumpkin"), "facing", side);
        crate::update::set_block(level, pos, carved, flags::ALL);
        crate::items::hurt_held(level, ctx, 1);
        crate::game_event(level, crate::GameEvent::Shear, pos, Some(ctx.player), None);
        UseResult::Success
    }
}
