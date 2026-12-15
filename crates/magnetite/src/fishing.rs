// Casting and reeling in the fishing rod.

use crate::entities::LeaseView;
use crate::packets::PlayerCtx;
use magnetite_entity::fresh;
use magnetite_entity::{
    Aabb, Effect, ThingKind, Vec3, item_info, new_bobber, player_hooks, sound_packet,
};
use magnetite_protocol::types::ItemStack;

// The bobber the player cast.
fn cast_bobber(ctx: &PlayerCtx<'_, '_, '_>) -> Option<i32> {
    let kind = magnetite_data::entities::by_name("minecraft:fishing_bobber")?.id;
    let view = LeaseView::new(ctx.lease, ctx.shared);
    let p = ctx.player.pos;
    let mut ids = Vec::new();
    view.ids_near(&Aabb::new(p, p).inflate(40.0, 40.0, 40.0), &mut ids);
    ids.into_iter().find(|&id| {
        view.entities
            .published(id)
            .is_some_and(|s| s.read().kind == kind)
            && (unsafe { view.entities.get_unchecked(id) })
                .and_then(|e| e.thing())
                .is_some_and(|t| t.owner == Some(ctx.id) && matches!(t.kind, ThingKind::Bobber(_)))
    })
}

fn sound(ctx: &mut PlayerCtx<'_, '_, '_>, name: &str, at: Vec3) {
    let seed = ctx.player.rng.next_long();
    if let Some(packet) = sound_packet(
        name,
        7,
        at,
        0.5,
        0.4 / (ctx.player.rng.next_float() * 0.4 + 0.8),
        seed,
    ) {
        ctx.out.effects.push(Effect::Sound { pos: at, packet });
    }
}

/// Casts a new bobber or reels the old one in. Returns true when the rod was used.
pub(crate) fn use_rod(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    hand: u8,
    item: &ItemStack,
    eye: [f64; 3],
    yaw: f32,
    pitch: f32,
) -> bool {
    let at = Vec3::new(eye[0], eye[1], eye[2]);
    if let Some(bid) = cast_bobber(ctx) {
        // Safe because the bobber is in this lease and is not the player.
        let before = ctx.out.effects.len();
        let mut hooked = None;
        let wear = match unsafe { ctx.shared.entities.get_unchecked(bid) } {
            Some(b) => {
                if crate::advancements::listens(ctx.player, "minecraft:fishing_rod_hooked") {
                    hooked = Some(crate::advancements::EntF::of(b));
                }
                b.reel_in(ctx.id, hand, ctx.player.pos, &mut ctx.out.effects)
            }
            None => 0,
        };
        if let Some(bobber) = hooked {
            let items: Vec<crate::advancements::ItemF> = ctx.out.effects[before..]
                .iter()
                .filter_map(|f| match f {
                    Effect::Spawn(e) => match &e.body {
                        magnetite_entity::Body::Item(d) => {
                            Some(crate::advancements::ItemF::of(&d.stack))
                        }
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            // A hooked entity wears the rod by five.
            if wear == 5 || !items.is_empty() {
                use crate::advancements::Arg;
                crate::advancements::fire(ctx.player, "minecraft:fishing_rod_hooked", || {
                    vec![
                        ("rod", Arg::Item(crate::advancements::ItemF::of(item))),
                        ("entity", Arg::Entity(bobber)),
                        ("item", Arg::Items(items)),
                    ]
                });
            }
        }
        // A catch spawns the loot and the experience.
        if ctx.out.effects[before..]
            .iter()
            .any(|f| matches!(f, Effect::Spawn(_)))
        {
            crate::stats::custom(ctx.player, "minecraft:fish_caught", 1);
        }
        if wear > 0 {
            wear_rod(ctx, hand, item, wear);
        }
        return true;
    }
    let luck = item_info::enchantment_level(item, "luck_of_the_sea");
    let lure = item_info::enchantment_level(item, "lure");
    let id = ctx.shared.entities.reserve_id();
    let mut b = new_bobber(id, ctx.id, at, yaw, pitch, luck, lure);
    // Paper asks before the throw sound and the spawn.
    if player_hooks::fish_listening() {
        let asked = fresh::show(None, b, |hook| {
            let step = player_hooks::FishStep {
                hook: hook.id,
                state: player_hooks::fish_state::FISHING,
                hand: Some(hand),
                caught: -1,
                catch: &ItemStack::empty(),
                exp: 0,
                at: eye,
            };
            player_hooks::fish(ctx.id, &step).cancelled
        });
        match asked {
            Some((left, false)) => b = left,
            _ => return false,
        }
    }
    ctx.out.effects.push(Effect::Spawn(Box::new(b)));
    sound(ctx, "minecraft:entity.fishing_bobber.throw", at);
    true
}

fn wear_rod(ctx: &mut PlayerCtx<'_, '_, '_>, hand: u8, item: &ItemStack, wear: i32) {
    let Some(p) = ctx.player.player() else {
        return;
    };
    if p.creative {
        return;
    }
    let slot = if hand == 0 { p.inventory.selected } else { 40 };
    let mut s = item.clone();
    let mut rng = magnetite_entity::Rng::new(ctx.shared.tick ^ ctx.id as u64);
    player_hooks::hurt(ctx.id, &mut s, wear, &mut |n| rng.next_int(n));
    crate::mobs::set_slot(ctx.player, slot, s);
}
