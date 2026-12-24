// Using an item on a block.

use super::adventure::may_use;
use super::player::{self, Me, me, pos_of, set_hand, tracking};
use crate::blocks::GameLevel;
use crate::entities::LeaseView;
use crate::game::{GameEntity, PlayerSim, Shared};
use crate::host::right;
use crate::host_level::suffocating;
use crate::packets::PlayerCtx;
use crate::plugin_events::{Denied, Placed, RightClick};
use crate::spawning::mob_spawner;
use magnetite_block::items::{self, blockentity, stack};
use magnetite_block::state::{self, block_id, default_of, prop, with, with_flag};
use magnetite_block::ticking::scaffold_distance;
use magnetite_block::{
    Dir, Level, PlaceContext, Pos, UseAction, UseContext, UseResult, behaviour, flags, offset,
    set_block,
};
use magnetite_data::{block_data, item_components};
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::pre_spawn::pre_spawn;
use magnetite_entity::{Aabb, Effect, GameOp, Level as _, Trust, Vec3};
use magnetite_lattice::TileLease;
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{SystemChat, UseItemOn};
use magnetite_protocol::types::{ComponentValue, ItemStack};
use magnetite_text::{Component, NamedColor};
use magnetite_world::BlockEntity;

type Lvl<'a, 'l> = GameLevel<'a, TileLease<'l>>;

/// Handles the use item on block packet.
pub(super) fn handle(ctx: &mut PlayerCtx<'_, '_, '_>, body: &[u8]) {
    let Ok(pkt) = UseItemOn::decode(&mut &body[..]) else {
        return;
    };
    super::ack(ctx.player, pkt.sequence);
    let Some(m) = me(ctx.player) else {
        return;
    };
    let hand = pkt.hand.clamp(0, 1) as u8;
    let Some(face) = Dir::from_id(pkt.face) else {
        return;
    };
    let pos = pos_of(pkt.pos);
    if !m.in_reach(pos, 1.0) {
        return;
    }
    let hit = [
        pos[0] as f64 + pkt.click_x as f64,
        pos[1] as f64 + pkt.click_y as f64,
        pos[2] as f64 + pkt.click_z as f64,
    ];
    let c = player::center(pos);
    if hit.iter().any(|h| !h.is_finite()) || (0..3).any(|i| (hit[i] - c[i]).abs() >= 1.0000001) {
        return;
    }
    let awaiting = ctx
        .player
        .player()
        .is_some_and(|p| p.awaiting_teleport.is_some());
    let (min_y, max_y) = magnetite_data::dims::y_range(ctx.player.dim);
    if pos[1] > max_y {
        build_limit_message(ctx.player, true, max_y);
        return;
    }
    if pos[1] < min_y {
        build_limit_message(ctx.player, false, min_y);
        return;
    }
    let mut result = UseResult::Pass;
    let attempt = placement_attempt(ctx.player, &player::held(ctx.player, hand), ctx.shared.tick);
    if player::under_spawn_protection(ctx, pos) {
        spawn_protection_message(ctx.player, pos);
    } else if awaiting || !player::may_interact(ctx, pos) {
        // Vanilla answers a refused use inside the height range with the too high message too.
        build_limit_message(ctx.player, true, max_y);
    } else {
        let held = player::held(ctx.player, hand);
        let click = RightClick {
            hand,
            target: Some((pos, face, Vec3::from_array(hit))),
            denied: Denied {
                block: m.spectator() && !leads_away(state_at(ctx, pos)),
                item: super::using::on_cooldown(ctx.player, &held, ctx.shared.tick),
                ..Denied::default()
            },
        };
        let denied = crate::plugin_events::right_click(ctx.id, &held, &click);
        crate::plugins::adopt(ctx);
        crate::plugins::adopt_block(ctx, pos);
        let held = player::held(ctx.player, hand);
        super::click::told(ctx.player, pos, hand, &held, denied.item);
        let clicked = state_at(ctx, pos);
        let mut by = By::Nothing;
        if denied.block {
            // The client already showed the use of the block.
            if !m.spectator() && !denied.item_allowed {
                result = UseResult::Success;
            }
        } else {
            let mapped = if denied.item || !allows(ctx, &m, &held, pos) {
                None
            } else {
                map_on_banner(ctx, &held, pos)
            };
            (result, by) = match mapped {
                Some(r) => (r, By::Item),
                None => interact(ctx, &m, hand, pos, face, hit, pkt.inside),
            };
        }
        if result.consumes() {
            count_use(ctx, &held, pos, clicked, by);
            advancement_hooks(ctx, &held, (hand, pos), by);
            if by == By::Item {
                super::using::after_use(ctx, &m, hand, &held);
            }
        }
        // The arm rests when the item may not be used.
        if denied.item && result == UseResult::Success {
            result = UseResult::Consume;
        }
        // Both vanilla checks run.
        if face == Dir::Up && !result.consumes() && pos[1] >= max_y && attempt {
            build_limit_message(ctx.player, true, max_y);
        }
        if !result.consumes() && attempt {
            if face == Dir::Up && pos[1] >= max_y {
                build_limit_message(ctx.player, true, max_y);
            } else if face == Dir::Down && pos[1] <= min_y {
                build_limit_message(ctx.player, false, min_y);
            }
        }
    }
    if result == UseResult::Success {
        swing(ctx, hand);
        crate::combat::reset_strength(ctx.player);
    }
    let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
    player::send_block(ctx.player, &level, pos);
    player::send_block(ctx.player, &level, offset(pos, face));
}

// What did the work of a click on a block.
#[derive(Debug, Clone, Copy, PartialEq)]
enum By {
    Nothing,
    /// The block with the held item.
    Block,
    /// The block without an item.
    EmptyHand,
    Item,
}

fn state_at(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos) -> u32 {
    player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks).block(pos)
}

fn allows(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, item: &ItemStack, pos: Pos) -> bool {
    let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
    may_use(&level, m, item, pos)
}

// True for blocks a spectator may click.
fn leads_away(state: u32) -> bool {
    let name = magnetite_block::state::name(state);
    matches!(
        name,
        "minecraft:nether_portal" | "minecraft:end_portal" | "minecraft:end_gateway"
    ) || crate::containers::has_menu(state)
}

// Counts a successful use in the statistics.
fn count_use(ctx: &mut PlayerCtx<'_, '_, '_>, held: &ItemStack, pos: Pos, clicked: u32, by: By) {
    let name = magnetite_block::state::name(clicked);
    let name = name.trim_start_matches("minecraft:");
    let worked = match by {
        By::Nothing => false,
        By::Item => {
            // A bucket fills a cauldron as an item.
            if name.ends_with("cauldron") && state_at(ctx, pos) != clicked {
                let item = magnetite_entity::item_info::item_name(held.item);
                crate::stats::used_on(ctx.player, name, item, false);
            }
            true
        }
        By::Block | By::EmptyHand => {
            let item = magnetite_entity::item_info::item_name(held.item);
            let empty = by == By::EmptyHand;
            let counts = crate::stats::used_on(ctx.player, name, item, empty);
            // A vault takes only the right key.
            counts && (name != "vault" || state_at(ctx, pos) != clicked)
        }
    };
    if worked && !held.is_empty() {
        crate::stats::item(ctx.player, crate::stats::Kind::Used, held.item, 1);
    }
}

// Counts a successful use of a block for advancements.
fn advancement_hooks(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    held: &ItemStack,
    (hand, pos): (u8, Pos),
    by: By,
) {
    use crate::advancements::{Arg, ItemF, LocF, fire};
    let state = state_at(ctx, pos);
    let place = |tool: &ItemStack| {
        let tool = Some(ItemF::of(tool));
        vec![("location", Arg::Loc(LocF { pos, state, tool }))]
    };
    if matches!(by, By::Block | By::Item) {
        fire(ctx.player, items::USED_ON, || place(held));
    }
    // A stack that became something else counts as used up.
    let left = player::held(ctx.player, hand);
    let left = Some(left).filter(|s| s.item == held.item);
    fire(ctx.player, "minecraft:any_block_use", || {
        place(&left.unwrap_or_default())
    });
}

// A filled map used on a banner adds or removes its marker.
fn map_on_banner(ctx: &mut PlayerCtx<'_, '_, '_>, held: &ItemStack, pos: Pos) -> Option<UseResult> {
    if held.is_empty() || stack::item_name(held.item) != "minecraft:filled_map" {
        return None;
    }
    let maps = ctx.player.player()?.maps.clone();
    let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
    let state = level.block(pos);
    if !magnetite_block::ticking::in_tag(state, "minecraft:banners") {
        return None;
    }
    let (map, be) = (crate::maps::map_id(held), level.block_entity(pos));
    Some(if crate::maps::toggle_banner(&maps, map, pos, state, be) {
        UseResult::Success
    } else {
        UseResult::Fail
    })
}

/// Tells the players tracking this player that a hand swung with its item.
pub(super) fn swing(ctx: &mut PlayerCtx<'_, '_, '_>, hand: u8) {
    let held = player::held(ctx.player, hand);
    let packet = crate::combat::swing_packet(ctx.id, hand, &held, false);
    ctx.out.effects.push(tracking(ctx.id, &packet));
}

/// The default swing of the main hand for the trackers.
pub(super) fn swing_default(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let packet = crate::combat::swing_packet(ctx.id, 0, &ItemStack::empty(), false);
    ctx.out.effects.push(tracking(ctx.id, &packet));
}

/// The main hand swings its attack animation for the trackers.
pub(super) fn punch(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let held = player::held(ctx.player, 0);
    let packet = crate::combat::swing_packet(ctx.id, 0, &held, true);
    ctx.out.effects.push(tracking(ctx.id, &packet));
}

// Spectators only look into containers and go through portals.
fn look_inside(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos) -> UseResult {
    let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks)
        .with_entities(ctx.shared.entities);
    let state = level.block(pos);
    if crate::dimension::portal_kind(state).is_some() {
        let (player, at) = (ctx.id, pos);
        let click = GameOp::ClickPortal { player, at };
        ctx.out.effects.push(Effect::Game(click));
        return UseResult::Consume;
    }
    let chest = block_data::is_a(state, "ChestBlock");
    if !crate::containers::has_menu(state)
        || chest && magnetite_block::blocks::chest_shut(&level, state, pos)
    {
        return UseResult::Pass;
    }
    crate::containers::open_block(ctx, pos);
    UseResult::Consume
}

fn interact(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    hand: u8,
    pos: Pos,
    face: Dir,
    hit: [f64; 3],
    inside: bool,
) -> (UseResult, By) {
    if m.spectator() {
        return (look_inside(ctx, pos), By::Nothing);
    }
    // Native plugin interact event first.
    if let Some(n) = crate::native_plugins::current()
        && n.interact(
            ctx.id,
            magnetite_api::event::InteractAction::RightClickBlock,
            Some(pos),
            hand,
        )
        .cancelled
    {
        super::click::deny_use(ctx.player);
        return (UseResult::Fail, By::Nothing);
    }
    let item = player::held(ctx.player, hand);
    let item_denied = super::click::item_denied(ctx.player);
    let main = player::held(ctx.player, 0);
    let off = player::held(ctx.player, 1);
    let suppress = m.sneaking && (!main.is_empty() || !off.is_empty());
    let mut uctx = UseContext {
        face,
        hit,
        inside,
        ..player::air_use(ctx, m, hand, item.clone())
    };
    let mut by = By::Nothing;
    let clicked =
        player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks).block(pos);
    // Game master blocks pass for anyone but a creative operator.
    let suppress = suppress || crate::gm_blocks::denied(ctx.shared, ctx.player, clicked);
    // Fences tie the player's leashed mobs to a knot with any hand.
    if !suppress
        && hand == 0
        && magnetite_block::ticking::in_tag(clicked, "minecraft:fences")
        && crate::vehicles::bind_to_knot(ctx, pos)
    {
        return (UseResult::Success, By::EmptyHand);
    }
    let result = {
        let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks)
            .with_entities(ctx.shared.entities)
            .acting_for(ctx.player)
            .asking(ctx.shared.host);
        let skip = Denied {
            block: suppress,
            item: item_denied,
            ..Denied::default()
        };
        use_item_on(&mut level, ctx.shared, m, &mut uctx, pos, skip, &mut by)
    };
    if by == By::EmptyHand {
        let state = state_at(ctx, pos);
        let tool = None;
        crate::advancements::fire(ctx.player, "minecraft:default_block_use", || {
            let place = crate::advancements::LocF { pos, state, tool };
            vec![("location", crate::advancements::Arg::Loc(place))]
        });
    }
    let result = if result == UseResult::Pass && !item_denied && allows(ctx, m, &uctx.item, pos) {
        by = By::Item;
        entity_item(ctx, m, &mut uctx, pos)
    } else {
        result
    };
    if result == UseResult::Consume
        && item_components::info(item.item).is_some_and(|i| i.class == "BrushItem")
    {
        super::using::start_brush(ctx, m, hand, item.clone());
    }
    if result == UseResult::Success
        && by == By::Item
        && item_components::info(item.item).is_some_and(|i| i.class == "BoneMealItem")
    {
        let done = magnetite_entity::gameevent::GameEvent::ItemInteractFinish;
        super::vibrate(ctx.player, &item, done, &mut ctx.out.effects);
    }
    if uctx.item != item {
        set_hand(ctx.player, hand, uctx.item.clone());
    }
    let actions = std::mem::take(&mut uctx.actions);
    super::actions::run(ctx, actions);
    (result, by)
}

fn use_item_on(
    level: &mut Lvl<'_, '_>,
    shared: &Shared<'_>,
    m: &Me,
    uctx: &mut UseContext,
    pos: Pos,
    skip: Denied,
    by: &mut By,
) -> UseResult {
    let state = level.block(pos);
    *by = By::Block;
    if !skip.block {
        let b = behaviour(state);
        let mut r = b.use_item_on(level, state, pos, uctx);
        if !r.consumes() && r != UseResult::Fail {
            let pre = items::use_on_pre(level, state, pos, uctx);
            if pre != UseResult::Pass {
                r = pre;
            }
        }
        if r.consumes() || r == UseResult::Fail {
            return r;
        }
        if r == UseResult::TryEmptyHand && uctx.hand == 0 {
            let r2 = b.use_without_item(level, state, pos, uctx);
            if r2.consumes() || r2 == UseResult::Fail {
                if r2.consumes() {
                    *by = By::EmptyHand;
                }
                return r2;
            }
        }
    }
    *by = By::Item;
    if uctx.item.is_empty() || skip.item {
        return UseResult::Pass;
    }
    // Adventure players only place on and use items on blocks the item lists.
    if !may_use(level, m, &uctx.item, pos) {
        return UseResult::Pass;
    }
    let count = uctx.item.count;
    let mut result = items::use_on(level, state, pos, uctx);
    // Lily pads and frogspawn go on the fluid the player looks at.
    let floats =
        item_components::info(uctx.item.item).is_some_and(|i| i.class == "PlaceOnFluidBlockItem");
    if result == UseResult::Pass && !floats {
        result = place_block_item(level, shared, m, uctx, pos);
    }
    if m.creative() {
        uctx.item.count = count;
    }
    result
}

// Block entity types of a block.
fn ensure_block_entity(level: &mut Lvl<'_, '_>, pos: Pos, state: u32) {
    if level.block_entity(pos).is_none()
        && let Some(kind) = block_data::block_entity(state)
    {
        level.set_block_entity(pos, BlockEntity::new(kind));
    }
}

// True when a living entity or another building blocker stands in the shape of a state.
fn obstructed(level: &mut Lvl<'_, '_>, shared: &Shared<'_>, by: i32, state: u32, pos: Pos) -> bool {
    let view = LeaseView::new(&*level.chunks(), shared);
    // Placement passes through scaffolding and powder snow.
    let placement = magnetite_entity::Shaper {
        entity: true,
        placement: true,
        ..magnetite_entity::Shaper::NONE
    };
    let shapes = magnetite_entity::shaped_boxes(&view, state, pos, &placement);
    if shapes.is_empty() {
        return false;
    }
    let boxes: Vec<Aabb> = shapes
        .iter()
        .map(|b| {
            Aabb::new(
                Vec3::new(
                    pos[0] as f64 + b[0],
                    pos[1] as f64 + b[1],
                    pos[2] as f64 + b[2],
                ),
                Vec3::new(
                    pos[0] as f64 + b[3],
                    pos[1] as f64 + b[4],
                    pos[2] as f64 + b[5],
                ),
            )
        })
        .collect();
    let area = boxes.iter().fold(boxes[0], |a, b| {
        Aabb::new(
            Vec3::new(
                a.min.x.min(b.min.x),
                a.min.y.min(b.min.y),
                a.min.z.min(b.min.z),
            ),
            Vec3::new(
                a.max.x.max(b.max.x),
                a.max.y.max(b.max.y),
                a.max.z.max(b.max.z),
            ),
        )
    });
    let mut ids = Vec::new();
    view.ids_near(&area, &mut ids);
    for id in ids {
        let Some(s) = view.entities.published(id).map(|p| p.read()) else {
            continue;
        };
        let Some(kind) = magnetite_data::entities::by_id(s.kind) else {
            continue;
        };
        if !(s.alive || kind.is_living()) || !blocks_building(kind) {
            continue;
        }
        let b = s.bbox();
        if !boxes.iter().any(|x| x.intersects(&b)) {
            continue;
        }
        // Spectators and marker stands and players the builder cannot see leave the spot free.
        let player = kind.name == "minecraft:player";
        if player && !shared.host.sight.sees(by, id) || view.spectator(id) || view.untouchable(id) {
            continue;
        }
        return true;
    }
    false
}

// Entities that stop block placing.
fn blocks_building(kind: &magnetite_data::entities::EntityTypeInfo) -> bool {
    if kind.category != "misc" {
        return true;
    }
    let n = kind.name.strip_prefix("minecraft:").unwrap_or(kind.name);
    n == "player"
        || matches!(n, "armor_stand" | "end_crystal" | "falling_block" | "tnt")
        || n.ends_with("boat")
        || n.ends_with("raft")
        || n.ends_with("minecart")
}

// Where scaffolding goes when a player builds on.
fn scaffold_spot(
    level: &Lvl<'_, '_>,
    ctx: PlaceContext,
    uctx: &mut UseContext,
) -> Option<PlaceContext> {
    let scaffold = |pos| state::is(level.block(pos), "minecraft:scaffolding");
    if !scaffold(ctx.pos) {
        return (scaffold_distance(level, ctx.pos) < 7).then_some(ctx);
    }
    let dir = match (ctx.sneaking, ctx.face) {
        (true, face) if uctx.inside => face.opposite(),
        (true, face) => face,
        (false, Dir::Up) => ctx.horizontal_facing(),
        (false, _) => Dir::Up,
    };
    let (_, max_y) = magnetite_data::dims::y_range(level.dim());
    let (mut at, mut steps) = (offset(ctx.pos, dir), 0);
    while steps < 7 {
        if !level.in_build_height(at[1]) {
            if at[1] > max_y {
                uctx.actions.push(UseAction::TooHigh(max_y));
            }
            return None;
        }
        if !scaffold(at) {
            let here = level.block(at);
            let step = dir.step();
            let hit = [0, 1, 2].map(|i| f64::from(at[i]) + 0.5 + f64::from(step[i]) * 0.5);
            return behaviour(here)
                .can_be_replaced(here, &ctx)
                .then(|| PlaceContext {
                    pos: at,
                    clicked: at,
                    face: dir,
                    hit,
                    replacing_clicked: true,
                    ..ctx
                });
        }
        at = offset(at, dir);
        steps += i32::from(dir.is_horizontal());
    }
    None
}

// Places the block of a block item next to or into the clicked block.
fn place_block_item(
    level: &mut Lvl<'_, '_>,
    shared: &Shared<'_>,
    m: &Me,
    uctx: &mut UseContext,
    clicked: Pos,
) -> UseResult {
    let Some(info) = item_components::info(uctx.item.item) else {
        return UseResult::Pass;
    };
    let Some(block) = info.block.as_deref() else {
        return UseResult::Pass;
    };
    // Game master blocks place only for a creative operator.
    if info.class == "GameMasterBlockItem" && !m.game_master(shared) {
        return UseResult::Fail;
    }
    let default = default_of(block);
    let clicked_state = level.block(clicked);
    let mut pctx = PlaceContext {
        pos: clicked,
        clicked,
        face: uctx.face,
        hit: uctx.hit,
        yaw: m.yaw,
        pitch: m.pitch,
        sneaking: m.sneaking,
        replacing_clicked: true,
        item: uctx.item.clone(),
        player: Some(m.id),
        dispensed: None,
    };
    let replace = behaviour(clicked_state).can_be_replaced(clicked_state, &pctx);
    pctx.replacing_clicked = replace;
    pctx.pos = if replace {
        clicked
    } else {
        offset(clicked, uctx.face)
    };
    let mut at = pctx.pos;
    if !crate::dimension::in_build_height(level.dimension(), at[1]) {
        return UseResult::Fail;
    }
    let mut existing = level.block(at);
    if !behaviour(existing).can_be_replaced(existing, &pctx) {
        return UseResult::Fail;
    }
    let scaffold = info.class == "ScaffoldingBlockItem";
    if scaffold {
        let Some(spot) = scaffold_spot(level, pctx, uctx) else {
            return UseResult::Fail;
        };
        pctx = spot;
        at = pctx.pos;
        existing = level.block(at);
    }
    // The wall variant checks survival itself.
    let (state, survives) = match (&info.wall_block, &info.attachment) {
        (Some(wall), attach) => {
            let attach = attach
                .as_deref()
                .and_then(Dir::from_name)
                .unwrap_or(Dir::Down);
            let s = standing_or_wall(level, &pctx, default, default_of(wall), attach);
            (s, true)
        }
        _ => {
            let mut s = behaviour(default).placement_state(&*level, &pctx, default);
            if block_data::is_a(default, "LecternBlock") && m.game_master(shared) {
                s = s.map(|s| with_flag(s, "has_book", blockentity::holds(&uctx.item, "Book")));
            }
            let ok = scaffold || s.is_some_and(|s| behaviour(s).can_survive(&*level, s, at));
            (s, ok)
        }
    };
    let Some(state) = state else {
        return UseResult::Fail;
    };
    let buildable = survives && !obstructed(level, shared, m.id, state, at);
    // Plugins may allow or deny the place.
    if !magnetite_block::plugin::can_build(at, m.id, state, buildable, uctx.hand) {
        return UseResult::Fail;
    }
    // Native plugin event first.
    if let Some(n) = crate::native_plugins::current()
        && n.block_place(m.id, at, state, existing, clicked, uctx.hand)
            .cancelled
    {
        return UseResult::Fail;
    }
    let block = Placed {
        at,
        new: state,
        old: existing,
    };
    let other = other_half(state, at).map(|(at, new)| Placed {
        at,
        new,
        old: level.block(at),
    });
    let (hand, held) = (uctx.hand, &uctx.item);
    let (host, dim) = (shared.host, shared.world.dim);
    let shown: Vec<_> = [Some(&block), other.as_ref()]
        .into_iter()
        .flatten()
        .map(|b| (b.at, b.new))
        .collect();
    let refused = host.show_blocks(dim, &shown, || {
        crate::plugin_events::block_place(m.id, &block, other.as_ref(), clicked, hand, held)
    });
    if refused {
        // The old blocks come back whatever a listener made of them.
        for (pos, _) in shown {
            host.written_blocks(dim, pos);
        }
        return UseResult::Fail;
    }
    if !set_block(level, at, state, flags::ALL_IMMEDIATE) {
        return UseResult::Fail;
    }
    crate::plugins::adopt_writes(host, dim, level, at);
    let mut placed = level.block(at);
    if block_id(placed) == block_id(state) {
        if let Some(ComponentValue::BlockState(props)) =
            stack::patched(&uctx.item, "minecraft:block_state")
        {
            let mut changed = placed;
            for (k, v) in props {
                changed = with(changed, k, v);
            }
            if changed != placed {
                set_block(level, at, changed, flags::CLIENTS);
                placed = changed;
            }
        }
        ensure_block_entity(level, at, placed);
        let item = uctx.item.clone();
        let trusted = m.trusted(shared, right::PLACE_DATA);
        if let Some(be) = level.block_entity_mut(at) {
            blockentity::apply_entity_data(be, &item, trusted);
            blockentity::apply_item(be, &item);
            level.texts_changed(at, None);
        }
        behaviour(placed).placed_by(level, placed, at, Some(m.id));
        items::count_use(level, items::PLACED, m.id, at, &uctx.item);
        if block_data::is_a(placed, "SignBlock") {
            uctx.actions.push(magnetite_block::UseAction::EditSign {
                pos: at,
                front: true,
                placed: true,
            });
        }
    }
    let sound = block_data::sound(placed);
    level.sound_by(
        Some(m.id),
        player::center(at),
        sound.place,
        (sound.volume + 1.0) / 2.0,
        sound.pitch * 0.8,
    );
    magnetite_block::game_event(
        level,
        magnetite_block::GameEvent::BlockPlace,
        at,
        Some(m.id),
        Some(placed),
    );
    if !m.creative() {
        uctx.item.count -= 1;
    }
    UseResult::Success
}

// The second block a door, bed or tall plant is made of.
fn other_half(state: u32, at: Pos) -> Option<(Pos, u32)> {
    if prop(state, "half") == Some("lower") {
        return Some((offset(at, Dir::Up), with(state, "half", "upper")));
    }
    if prop(state, "part") == Some("foot") {
        let facing = Dir::from_name(prop(state, "facing")?)?;
        return Some((offset(at, facing), with(state, "part", "head")));
    }
    None
}

// Standing or wall variant for signs, torches and banners.
fn standing_or_wall(
    level: &Lvl<'_, '_>,
    pctx: &PlaceContext,
    standing: u32,
    wall: u32,
    attach: Dir,
) -> Option<u32> {
    let wall_state = behaviour(wall).placement_state(level, pctx, wall);
    for dir in pctx.nearest_looking_directions() {
        if dir == attach.opposite() {
            continue;
        }
        let possible = if dir == attach {
            behaviour(standing).placement_state(level, pctx, standing)
        } else {
            wall_state
        };
        if let Some(s) = possible
            && behaviour(s).can_survive(level, s, pctx.pos)
        {
            return Some(s);
        }
    }
    None
}

// Armor stands and end crystals are placed as entities where the click lands.
fn entity_item(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    uctx: &mut UseContext,
    clicked: Pos,
) -> UseResult {
    let name = stack::item_name(uctx.item.item);
    if item_components::info(uctx.item.item).is_some_and(|i| i.class == "SpawnEggItem") {
        return spawn_egg(ctx, m, uctx, clicked, true);
    }
    if let Some(ok) = crate::vehicles::use_on_block(
        ctx,
        name,
        clicked,
        (uctx.face.id() as u8, uctx.hit),
        uctx.hand,
        &uctx.item,
    ) {
        if ok && !m.creative() {
            uctx.item.count -= 1;
        }
        return if ok {
            UseResult::Success
        } else {
            UseResult::Fail
        };
    }
    if let Some(color) = magnetite_entity::cushion_color(name) {
        return place_cushion(ctx, m, uctx, clicked, color);
    }
    let (kind, at) = match name {
        "minecraft:armor_stand" => {
            if uctx.face == Dir::Down {
                return UseResult::Fail;
            }
            // A replaceable clicked block is taken over.
            let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
            let at = if magnetite_block::state::is_replaceable(level.block(clicked)) {
                clicked
            } else {
                offset(clicked, uctx.face)
            };
            ("minecraft:armor_stand", at)
        }
        "minecraft:end_crystal" => ("minecraft:end_crystal", offset(clicked, Dir::Up)),
        _ => return UseResult::Pass,
    };
    let free = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks)
            .with_entities(ctx.shared.entities);
        let base = level.block(clicked);
        let air = |p: Pos| magnetite_block::state::is_air(level.block(p));
        let up = offset(at, Dir::Up);
        if kind == "minecraft:end_crystal" {
            matches!(
                magnetite_block::state::name(base),
                "minecraft:obsidian" | "minecraft:bedrock"
            ) && air(at)
                && air(up)
        } else {
            // The stand box must touch no block shape and no entity.
            let (x, y, z) = (at[0] as f64 + 0.5, at[1] as f64, at[2] as f64 + 0.5);
            let (lo, hi) = ([x - 0.25, y, z - 0.25], [x + 0.25, y + 1.975, z + 0.25]);
            let blocked = [offset(at, Dir::Down), at, up].iter().any(|&p| {
                magnetite_data::blocks::collision_boxes(level.block(p))
                    .iter()
                    .any(|b| {
                        let o = [p[0] as f64, p[1] as f64, p[2] as f64];
                        (0..3).all(|k| o[k] + b[k] < hi[k] && o[k] + b[k + 3] > lo[k])
                    })
            });
            let e = 1.0e-7;
            let crowded = level
                .entities_in_box(lo.map(|v| v + e), hi.map(|v| v - e))
                .iter()
                .any(|r| !r.spectator);
            !blocked && !crowded
        }
    };
    if !free {
        return UseResult::Fail;
    }
    let id = ctx.shared.entities.reserve_id();
    let lift = if kind == "minecraft:armor_stand" {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        items::egg::stand_offset(&level, at, kind, true)
    } else {
        0.0
    };
    let p = Vec3::new(at[0] as f64 + 0.5, at[1] as f64 + lift, at[2] as f64 + 0.5);
    let Some(mut e) = magnetite_entity::new_static(id, kind, p, magnetite_entity::entity_rng())
    else {
        return UseResult::Pass;
    };
    if kind == "minecraft:armor_stand" {
        e = item_config(e, &uctx.item, trust(ctx.shared, ctx.player));
        let yaw = magnetite_entity::mth::wrap_degrees(m.yaw - 180.0);
        e.yaw = ((yaw + 22.5) / 45.0).floor() * 45.0;
        e.head_yaw = e.yaw;
        e.body_yaw = e.yaw;
    }
    let reason = SpawnReason::SpawnerEgg;
    let Some(e) = crate::plugin_events::place_entity(ctx.id, e, clicked, uctx.face, uctx.hand)
    else {
        return UseResult::Fail;
    };
    let Some(e) = crate::plugin_events::spawn(e, reason, None) else {
        return UseResult::Fail;
    };
    let stand = kind == "minecraft:armor_stand";
    let placed_at = if stand {
        e.pos.to_array()
    } else {
        magnetite_entity::gameevent::center(at)
    };
    ctx.out
        .effects
        .push(magnetite_entity::Effect::Spawn(Box::new(e)));
    if kind == "minecraft:end_crystal" {
        crate::end_fight::poke(ctx.player.dim);
    }
    {
        let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        magnetite_block::game_event_at(
            &mut level,
            magnetite_block::GameEvent::EntityPlace,
            placed_at,
            Some(m.id),
            None,
        );
    }
    if stand {
        let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        level.sound(
            p.to_array(),
            "minecraft:entity.armor_stand.place",
            0.75,
            0.8,
        );
    }
    if !m.creative() {
        uctx.item.count -= 1;
    }
    UseResult::Success
}

// Block reads of a level for entity physics helpers.
struct Cells<'a>(&'a dyn magnetite_block::Level);

impl magnetite_entity::BlockView for Cells<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.0.block([x, y, z])
    }
}

// Face and point where a line enters the collision shape of a block.
fn collision_hit(state: u32, pos: Pos, from: Vec3, to: Vec3) -> Option<(Dir, [f64; 3])> {
    let [x, y, z] = pos.map(f64::from);
    let boxes = magnetite_data::blocks::collision_boxes(state).iter();
    let boxes = boxes.map(|b| {
        let corner = |i: usize| Vec3::new(x + b[i], y + b[i + 1], z + b[i + 2]);
        Aabb::new(corner(0), corner(3))
    });
    let hit = magnetite_entity::clip_shape(from, to, boxes)?;
    let way = hit.normal.to_array().map(|c| c as i32);
    let face = Dir::ALL.into_iter().find(|d| d.step() == way)?;
    Some((face, (from + (to - from) * hit.at).to_array()))
}

// Sets a cushion on top of the clicked block.
fn place_cushion(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    uctx: &mut UseContext,
    clicked: Pos,
    color: u8,
) -> UseResult {
    let mut spot = (uctx.face, uctx.hit);
    {
        // Some blocks are soft to the look but not to a cushion.
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        let state = level.block(clicked);
        if magnetite_block::ticking::in_tag(state, "minecraft:cushion_uses_collision_shape") {
            let (eye, to) = (Vec3::from_array(m.eye), Vec3::from_array(uctx.hit));
            let past = to + (to - eye).normalize() * 0.001;
            spot = collision_hit(state, clicked, eye, past).unwrap_or(spot);
        }
    }
    let (face, hit) = spot;
    if face != Dir::Up {
        return UseResult::Fail;
    }
    let (at, ok, taken) = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks)
            .with_entities(ctx.shared.entities);
        let cell = if magnetite_block::state::is_replaceable(level.block(clicked)) {
            clicked
        } else {
            offset(clicked, Dir::Up)
        };
        let at = Vec3::new(cell[0] as f64 + 0.5, hit[1], cell[2] as f64 + 0.5);
        let ok = magnetite_entity::cushion_fits(&Cells(&level), at, &suffocating);
        let lo = [at.x - 0.5, at.y, at.z - 0.5];
        let hi = [at.x + 0.5, at.y + 0.25, at.z + 0.5];
        let taken = level
            .entities_in_box(lo, hi)
            .iter()
            .any(|r| r.kind == "minecraft:cushion");
        (at, ok, taken)
    };
    if !ok || taken {
        return UseResult::Fail;
    }
    let id = ctx.shared.entities.reserve_id();
    let yaw = ((m.yaw + 45.0).rem_euclid(360.0) / 90.0).floor() * 90.0;
    let e = magnetite_entity::new_cushion(id, at, yaw, color, magnetite_entity::entity_rng());
    let mut e = item_config(e, &uctx.item, trust(ctx.shared, ctx.player));
    e.pos = at;
    e.yaw = yaw;
    let Some(e) = crate::plugin_events::place_entity(ctx.id, e, clicked, uctx.face, uctx.hand)
    else {
        return UseResult::Fail;
    };
    ctx.out
        .effects
        .push(magnetite_entity::Effect::Spawn(Box::new(e)));
    let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
    level.sound(at.to_array(), "minecraft:entity.cushion.place", 0.75, 0.8);
    magnetite_block::game_event_at(
        &mut level,
        magnetite_block::GameEvent::EntityPlace,
        at.to_array(),
        Some(m.id),
        None,
    );
    if !m.creative() {
        uctx.item.count -= 1;
    }
    UseResult::Success
}

/// Places the block of a lily pad or frogspawn on the water surface the player aims at.
pub(super) fn place_on_water(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    hand: u8,
    item: ItemStack,
) -> UseResult {
    let mut uctx = player::air_use(ctx, m, hand, item.clone());
    let aim = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        items::bucket::raycast(&level, &uctx, true)
    };
    let Some((pos, face)) = aim else {
        return UseResult::Pass;
    };
    if !player::may_interact(ctx, pos) {
        return UseResult::Fail;
    }
    uctx.face = face;
    let place_at = offset(pos, Dir::Up);
    let result = {
        let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        place_block_item(&mut level, ctx.shared, m, &mut uctx, place_at)
    };
    if uctx.item != item {
        set_hand(ctx.player, hand, uctx.item);
    }
    // A pad that found no room above the build limit says so.
    let (_, max_y) = magnetite_data::dims::y_range(ctx.player.dim);
    if !result.consumes() && place_at[1] > max_y {
        build_limit_message(ctx.player, true, max_y);
    }
    result
}

// True for a held item that tries to place a block or fluid and is ready.
fn placement_attempt(p: &crate::game::GameEntity, held: &ItemStack, tick: u64) -> bool {
    if held.is_empty() {
        return false;
    }
    let Some(info) = item_components::info(held.item) else {
        return false;
    };
    let filled_bucket =
        info.is_a("BucketItem") && stack::item_name(held.item) != "minecraft:bucket";
    let placer = info.is_a("BlockItem")
        || filled_bucket
        || info.is_a("FlintAndSteelItem")
        || info.is_a("FireChargeItem");
    placer && !super::using::on_cooldown(p, held, tick)
}

/// Tells a player in red above the hotbar that spawn protection stopped a change.
pub(crate) fn spawn_protection_message(p: &crate::game::GameEntity, pos: Pos) {
    if let Some(pl) = p.player() {
        let at = format!("{}, {}, {}", pos[0], pos[1], pos[2]);
        pl.link
            .send(&magnetite_protocol::packets::play::SystemChat {
                message: magnetite_text::Component::translate(
                    "build.spawn_protection",
                    vec![magnetite_text::Component::text(at)],
                )
                .color(magnetite_text::NamedColor::Red),
                overlay: true,
            });
    }
}

/// Tells a player in red above the hotbar that a build went past a height limit.
pub(crate) fn build_limit_message(p: &crate::game::GameEntity, too_high: bool, limit: i32) {
    let key = if too_high {
        "build.tooHigh"
    } else {
        "build.tooLow"
    };
    red_overlay(p, key, vec![Component::text(limit.to_string())]);
}

/// Shows a translated message in red above the hotbar.
pub(crate) fn red_overlay(p: &GameEntity, key: &str, args: Vec<Component>) {
    if let Some(pl) = p.player() {
        pl.link.send(&SystemChat {
            message: Component::translate(key, args).color(NamedColor::Red),
            overlay: true,
        });
    }
}

/// How far the entity data of the items of a player counts.
pub(crate) fn trust(shared: &Shared<'_>, player: &GameEntity) -> Trust {
    let op = shared.lists.lock().level(player.uuid) > 0;
    let moves = |p: &PlayerSim| p.host.may(right::PLACE_DATA, op);
    Trust {
        guarded: op,
        moves: player.player().is_some_and(moves),
    }
}

/// The entity type a spawn egg brings.
pub(crate) fn egg_kind(egg: &ItemStack) -> Option<&'static str> {
    const DATA: &str = "minecraft:entity_data";
    if let Some(ComponentValue::TypedData(d)) = stack::patched(egg, DATA) {
        let kind = u32::try_from(d.kind).ok()?;
        return magnetite_data::entities::by_id(kind).map(|k| k.name);
    }
    if egg.is_empty() || stack::removed(egg, DATA) {
        return None;
    }
    stack::default_component(egg, DATA).and_then(|v| v["id"].as_str())
}

// Spawn eggs create their mob where the click lands. On dry land it stands on what is there.
fn spawn_egg(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    uctx: &mut UseContext,
    clicked: Pos,
    dry: bool,
) -> UseResult {
    let Some(kind) = egg_kind(&uctx.item) else {
        return UseResult::Pass;
    };
    if !items::egg::may_exist(kind, crate::survival::rules::difficulty().into()) {
        return UseResult::Fail;
    }
    // An egg on a mob or trial spawner sets what it spawns.
    let own = trust(ctx.shared, ctx.player);
    let data = match stack::patched(&uctx.item, "minecraft:entity_data") {
        Some(ComponentValue::TypedData(d)) if own.guarded => d.tag.as_compound().cloned(),
        _ => None,
    };
    let set = {
        let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        crate::spawning::mob_spawner::use_egg(&mut level, clicked, kind, data.as_ref(), m.id)
    };
    match set {
        Some(true) => {
            if !m.creative() {
                uctx.item.count -= 1;
            }
            return UseResult::Success;
        }
        Some(false) => {
            if let Some(p) = ctx.player.player() {
                p.link.send(&magnetite_protocol::packets::play::SystemChat {
                    message: magnetite_text::Component::translate(
                        "advMode.notEnabled.spawner",
                        vec![],
                    ),
                    overlay: false,
                });
            }
            return UseResult::Fail;
        }
        None => {}
    }
    let solid = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        !magnetite_data::blocks::collision_boxes(level.block(clicked)).is_empty()
    };
    let at = if solid {
        offset(clicked, uctx.face)
    } else {
        clicked
    };
    if !pre_spawn(kind, at, SpawnReason::SpawnerEgg, None).allowed() {
        return UseResult::Fail;
    }
    let hatched = {
        let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks)
            .with_entities(ctx.shared.entities);
        let lift = match dry {
            true => items::egg::stand_offset(&level, at, kind, solid && uctx.face == Dir::Up),
            false => 0.0,
        };
        let known = mob_spawner::facts(&ctx.shared.world, ctx.shared.spawn);
        let hatch = mob_spawner::Hatch {
            kind,
            at: [at[0] as f64 + 0.5, at[1] as f64 + lift, at[2] as f64 + 0.5],
            reason: SpawnReason::SpawnerEgg,
            egg: &uctx.item,
            trust: own,
        };
        mob_spawner::hatch(&mut level, known, hatch)
    };
    let Some((e, along)) = hatched else {
        return UseResult::Fail;
    };
    let Some(e) = crate::spawn_hooks::ask(e, ctx.player.dim) else {
        return UseResult::Fail;
    };
    ctx.out
        .effects
        .push(magnetite_entity::Effect::Spawn(Box::new(e)));
    ctx.out.effects.extend(along);
    {
        let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        magnetite_block::game_event(
            &mut level,
            magnetite_block::GameEvent::EntityPlace,
            at,
            Some(m.id),
            None,
        );
    }
    if !m.creative() {
        uctx.item.count -= 1;
    }
    UseResult::Success
}

/// An entity with what the item that places it says about it.
pub(crate) fn item_config(
    e: magnetite_entity::Entity<std::convert::Infallible>,
    item: &ItemStack,
    trust: Trust,
) -> magnetite_entity::Entity<std::convert::Infallible> {
    let kind = e.kind.name;
    let Some(mut saved) = magnetite_entity::nbt::entity_to_nbt(&e) else {
        return e;
    };
    if !magnetite_entity::dress(&mut saved, item, kind, trust) {
        return e;
    }
    saved.shift_remove("id");
    let at = magnetite_entity::nbt::entity_pos(&saved).unwrap_or(e.pos);
    match magnetite_entity::nbt::entity_from_nbt(kind, at, &saved, e.id) {
        Some(mut loaded) => {
            loaded.uuid = e.uuid;
            // Rolled gear stays the way it is.
            if let (Some(new), Some(old)) = (loaded.mob_mut(), e.mob()) {
                new.x.equip.done = old.x.equip.done;
                new.x.equip.pickup = old.x.equip.pickup;
            }
            loaded
        }
        None => e,
    }
}

/// Spawn eggs used on a fluid source spawn their mob in it.
pub(super) fn spawn_egg_on_water(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    hand: u8,
    item: ItemStack,
) -> UseResult {
    let mut uctx = player::air_use(ctx, m, hand, item.clone());
    let (aim, liquid) = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        let aim = items::bucket::raycast(&level, &uctx, true);
        let liquid = aim.is_some_and(|(p, _)| {
            let s = level.block(p);
            magnetite_data::blocks::fluid(s) != magnetite_data::blocks::Fluid::None
                && magnetite_data::blocks::collision_boxes(s).is_empty()
        });
        (aim, liquid)
    };
    let Some((pos, face)) = aim.filter(|_| liquid) else {
        return UseResult::Pass;
    };
    let behind = offset(pos, face.opposite());
    if !player::may_interact(ctx, pos) || !allows(ctx, m, &item, behind) {
        return UseResult::Fail;
    }
    uctx.face = face;
    let r = spawn_egg(ctx, m, &mut uctx, pos, false);
    if uctx.item != item {
        set_hand(ctx.player, hand, uctx.item);
    }
    r
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod place_tests;
