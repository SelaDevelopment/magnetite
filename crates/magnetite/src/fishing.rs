// Casting and reeling in the fishing rod.

use crate::advancements::{self, Arg, EntF, ItemF};
use crate::entities::LeaseView;
use crate::game::GameEntity;
use crate::packets::PlayerCtx;
use magnetite_entity::enchant_fx::{EnchantContext, modify_value};
use magnetite_entity::fresh;
use magnetite_entity::gameevent::GameEvent;
use magnetite_entity::{
    Aabb, Angler, Effect, NEUTRAL, Reel, Rng, ThingKind, Vec3, new_bobber, player_hooks,
    sound_packet,
};
use magnetite_inventory::stack::in_tag;
use magnetite_protocol::types::ItemStack;

// The bobber the player cast.
pub(crate) fn cast_bobber(ctx: &PlayerCtx<'_, '_, '_>) -> Option<i32> {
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
                .filter(|e| !e.removed)
                .and_then(|e| e.thing())
                .is_some_and(|t| t.owner == Some(ctx.id) && matches!(t.kind, ThingKind::Bobber(_)))
    })
}

// What a bobber holds with its stack when it is an item. A free bobber stands for itself.
fn on_hook(ctx: &PlayerCtx<'_, '_, '_>, bobber: &GameEntity) -> (EntF, Option<ItemF>) {
    let hooked = match bobber.thing().map(|t| &t.kind) {
        Some(ThingKind::Bobber(b)) => b.hooked.map(|h| h.id),
        _ => None,
    };
    let view = LeaseView::new(ctx.lease, ctx.shared);
    let mut ids = Vec::new();
    view.ids_near(&bobber.bbox().inflate(8.0, 8.0, 8.0), &mut ids);
    let hooked = hooked.filter(|id| ids.contains(id) && *id != ctx.id);
    // Safe because the hooked entity is in this lease and is neither the player nor the bobber.
    match hooked.and_then(|id| unsafe { view.entities.get_unchecked(id) }) {
        Some(e) => {
            let dropped = (e.kind.name == "minecraft:item").then(|| e.slot_item(0));
            (EntF::of(e), dropped.flatten().map(|s| ItemF::of(&s)))
        }
        None => (EntF::of(bobber), None),
    }
}

/// The player who reels a bobber in.
pub(crate) fn angler(e: &GameEntity, hand: u8) -> Angler {
    Angler {
        id: e.id,
        pos: e.pos,
        hand,
        rod: crate::interact::held(e, hand),
        luck: crate::combat::attribute(e, "luck") as f32,
    }
}

// A sound at the player.
fn sound(ctx: &mut PlayerCtx<'_, '_, '_>, name: &str, volume: f32) {
    let at = ctx.player.pos;
    let seed = ctx.player.rng.next_long();
    let pitch = 0.4 / (ctx.player.rng.next_float() * 0.4 + 0.8);
    if let Some(packet) = sound_packet(name, NEUTRAL, at, volume, pitch, seed) {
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
        let mut hooked = None;
        let by = angler(ctx.player, hand);
        let reel = match unsafe { ctx.shared.entities.get_unchecked(bid) } {
            Some(b) => {
                if advancements::listens(ctx.player, "minecraft:fishing_rod_hooked") {
                    hooked = Some(on_hook(ctx, b));
                }
                b.reel_in(&by, &mut ctx.out.effects)
            }
            None => Reel::default(),
        };
        if let (Some((entity, dropped)), Some(catch)) = (hooked, &reel.catch) {
            let items = catch.iter().map(ItemF::of).chain(dropped).collect();
            advancements::fire(ctx.player, "minecraft:fishing_rod_hooked", || {
                vec![
                    ("rod", Arg::Item(ItemF::of(item))),
                    ("entity", Arg::Entity(entity)),
                    ("item", Arg::Items(items)),
                ]
            });
        }
        let caught = reel.catch.unwrap_or_default();
        let fish = caught.iter().filter(|s| in_tag(s.item, "minecraft:fishes"));
        let fish = fish.count() as i32;
        if reel.wear > 0 && fish > 0 {
            crate::stats::custom(ctx.player, "minecraft:fish_caught", fish);
        }
        if reel.wear > 0 {
            wear_rod(ctx, hand, item, reel.wear);
        }
        sound(ctx, "minecraft:entity.fishing_bobber.retrieve", 1.0);
        crate::interact::vibrate(
            ctx.player,
            item,
            GameEvent::ItemInteractFinish,
            &mut ctx.out.effects,
        );
        return true;
    }
    let now = Some(ctx.shared.tick);
    // A bobber cast in this tick is not in the world yet.
    if ctx
        .player
        .player()
        .is_some_and(|p| p.actions.cast_tick == now)
    {
        return false;
    }
    let luck = rod_value(ctx.player, item, "fishing_luck_bonus") as i32;
    let lure = (rod_value(ctx.player, item, "fishing_time_reduction") * 20.0) as i32;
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
    if let Some(p) = ctx.player.player_mut() {
        p.actions.cast_tick = now;
    }
    ctx.out.effects.push(Effect::Spawn(Box::new(b)));
    sound(ctx, "minecraft:entity.fishing_bobber.throw", 0.5);
    crate::interact::vibrate(
        ctx.player,
        item,
        GameEvent::ItemInteractStart,
        &mut ctx.out.effects,
    );
    true
}

// What the enchantments of a rod add to a fishing value.
fn rod_value(e: &GameEntity, rod: &ItemStack, component: &str) -> f32 {
    let who = crate::combat::loot_of(e);
    let ctx = EnchantContext {
        this: Some(&who),
        tool: Some(rod),
        origin: Some(e.pos.to_array()),
        ..Default::default()
    };
    let mut rng = Rng::new(e.age as u64);
    modify_value(component, rod, ctx, 0.0, &mut rng).max(0.0)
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
    let name = crate::wear::hand_slot(slot);
    crate::wear::hurt(ctx.player, &mut s, wear, name, &mut ctx.out.effects);
    crate::mobs::set_slot(ctx.player, slot, s);
}
