use crate::behaviour::behaviour;
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::state::{block_id, default_of, is_air};

// Fluid block left behind when a block holding fluid is removed.
pub fn fluid_remainder(state: u32) -> u32 {
    use magnetite_data::blocks::{Fluid, fluid};
    match fluid(state) {
        Fluid::Water if crate::state::is(state, "minecraft:water") => state,
        Fluid::Lava if crate::state::is(state, "minecraft:lava") => state,
        Fluid::Water => default_of("minecraft:water"),
        Fluid::Lava => default_of("minecraft:lava"),
        Fluid::None => 0,
    }
}

/// Sets a block with vanilla side effects.
pub fn set_block(level: &mut dyn Level, pos: Pos, state: u32, flags: u32) -> bool {
    set_block_limited(level, pos, state, flags, flags::LIMIT)
}

/// Places a block like the setblock command.
pub fn command_set_block(level: &mut dyn Level, pos: Pos, state: u32, strict: bool) -> bool {
    let old = level.block(pos);
    let placed = command_place_block(level, pos, state, strict);
    if !strict {
        command_block_placed(level, pos, old);
    }
    placed
}

/// Puts a block of a command down without telling the blocks around it.
pub fn command_place_block(level: &mut dyn Level, pos: Pos, state: u32, strict: bool) -> bool {
    let mut state = state;
    if strict {
        return set_block(level, pos, state, flags::CLIENTS | STRICT);
    }
    let mut new = state;
    for dir in Dir::SHAPE_ORDER {
        let npos = offset(pos, dir);
        let n = level.block(npos);
        new = behaviour(new).update_shape(level, new, pos, dir, npos, n);
    }
    if !is_air(new) {
        state = new;
    }
    let fl = flags::CLIENTS | flags::SKIP_BLOCK_ENTITY_SIDEEFFECTS;
    set_block(level, pos, state, fl)
}

/// Tells the blocks around a block a command put down.
pub fn command_block_placed(level: &mut dyn Level, pos: Pos, old: u32) {
    let now = level.block(pos);
    if block_id(old) != block_id(now) {
        behaviour(old).affect_neighbors_after_removal(level, old, pos, false);
    }
    update_neighbors_at(level, pos, block_id(now));
    if crate::redstone::analog_output(level, now, pos).is_some() {
        update_neighbour_for_output_signal(level, pos, block_id(now));
    }
}

/// Update flags of a strict command write.
pub const STRICT: u32 = 816;

// Block classes that hand their block entity on when one block turns into another.
const SHARED_ENTITY: [&str; 2] = ["CopperChestBlock", "CopperGolemStatueBlock"];

/// True when a change from one state to another keeps the block entity.
pub fn keeps_block_entity(old: u32, new: u32) -> bool {
    use magnetite_data::block_data::is_a;
    block_id(old) == block_id(new)
        || SHARED_ENTITY
            .iter()
            .any(|class| is_a(old, class) && is_a(new, class))
}

/// Sets a block with a limit on chained shape updates.
pub fn set_block_limited(level: &mut dyn Level, pos: Pos, state: u32, fl: u32, limit: i32) -> bool {
    let old = level.block(pos);
    if old == state {
        return false;
    }
    if level.write(pos, state).is_none() {
        return false;
    }
    if block_id(old) != block_id(state)
        && level.block_entity(pos).is_some()
        && !keeps_block_entity(old, state)
    {
        if fl & flags::SKIP_BLOCK_ENTITY_SIDEEFFECTS == 0 {
            behaviour(old).pre_remove(level, old, pos);
        }
        crate::blocks::block_entity_gone(level, pos);
        level.remove_block_entity(pos);
    }
    follow_block(level, pos, [old, state], fl, limit);
    true
}

/// Runs the updates of a block that was written without them.
pub fn block_written(level: &mut dyn Level, pos: Pos, old: u32, state: u32) {
    // Updates of another block can have changed it again.
    if level.block(pos) == state {
        follow_block(level, pos, [old, state], flags::ALL, flags::LIMIT);
    }
}

// Runs what follows after the state of a block changed.
fn follow_block(level: &mut dyn Level, pos: Pos, [old, state]: [u32; 2], fl: u32, limit: i32) {
    let moved = fl & flags::MOVE_BY_PISTON != 0;
    let changed_block = block_id(old) != block_id(state);
    if (changed_block || crate::redstone::rail::is_rail(state))
        && (fl & flags::NEIGHBORS != 0 || moved)
    {
        behaviour(old).affect_neighbors_after_removal(level, old, pos, moved);
    }
    if fl & flags::SKIP_ON_PLACE == 0 {
        behaviour(state).on_place(level, state, pos, old, moved);
    }
    if level.block_entity(pos).is_none()
        && let Some(be) = behaviour(state).new_block_entity(state)
    {
        level.set_block_entity(pos, be);
    }
    if fl & flags::NEIGHBORS != 0 {
        update_neighbors_at(level, pos, block_id(old));
        if crate::redstone::analog_output(level, state, pos).is_some() {
            update_neighbour_for_output_signal(level, pos, block_id(state));
        }
    }
    if fl & flags::KNOWN_SHAPE == 0 && limit > 0 {
        let inner = fl & !(flags::NEIGHBORS | flags::SUPPRESS_DROPS);
        behaviour(old).update_indirect_neighbour_shapes(level, old, pos, inner, limit - 1);
        // A cancelled physics event of the changed block skips its shape updates.
        if !crate::plugin::physics(pos, state, pos) {
            update_neighbour_shapes(level, pos, state, inner, limit - 1);
            behaviour(state).update_indirect_neighbour_shapes(level, state, pos, inner, limit - 1);
        }
    }
}

/// Tells comparators next to or behind a conductor that a container changed.
pub fn update_neighbour_for_output_signal(level: &mut dyn Level, pos: Pos, source: u32) {
    for dir in Dir::PLANE {
        let mut npos = offset(pos, dir);
        if !level.is_loaded(npos) {
            continue;
        }
        let mut n = level.block(npos);
        if crate::state::is(n, "minecraft:comparator") {
            queue(level, Update::Full(n, npos, source, false));
        } else if crate::redstone::is_conductor(n) {
            npos = offset(npos, dir);
            n = level.block(npos);
            if crate::state::is(n, "minecraft:comparator") {
                queue(level, Update::Full(n, npos, source, false));
            }
        }
    }
}

/// Tells the six neighbours that a block changed.
pub fn update_neighbors_at(level: &mut dyn Level, pos: Pos, source: u32) {
    queue(level, Update::Multi(pos, source, None, 0));
}

/// Tells the neighbours except one side that a block changed.
pub fn update_neighbors_except(level: &mut dyn Level, pos: Pos, source: u32, skip: Dir) {
    queue(level, Update::Multi(pos, source, Some(skip), 0));
}

/// Runs neighbor changed on one block.
pub fn neighbor_changed(level: &mut dyn Level, pos: Pos, source: u32) {
    queue(level, Update::Simple(pos, source));
}

/// Runs neighbor changed on one block at once without asking plugins.
pub fn neighbor_changed_unasked(level: &mut dyn Level, pos: Pos, source: u32) {
    if level.is_loaded(pos) {
        let state = level.block(pos);
        behaviour(state).neighbor_changed(level, state, pos, source, false);
    }
}

// Neighbour update waiting in the collecting updater.
enum Update {
    Simple(Pos, u32),
    Full(u32, Pos, u32, bool),
    Multi(Pos, u32, Option<Dir>, usize),
    Shape(Dir, u32, Pos, Pos, u32, i32),
}

#[derive(Default)]
struct Collector {
    stack: Vec<Update>,
    added: Vec<Update>,
    count: usize,
}

thread_local! {
    static COLLECTOR: std::cell::RefCell<Collector> = std::cell::RefCell::new(Collector::default());
}

struct Reset;

impl Drop for Reset {
    fn drop(&mut self) {
        COLLECTOR.with(|c| *c.borrow_mut() = Collector::default());
    }
}

// Adds an update and runs the queue when it is not already running.
fn queue(level: &mut dyn Level, update: Update) {
    let limit = level.max_chained_neighbor_updates();
    let source = update_pos(&update);
    let (running, cut) = COLLECTOR.with(|c| {
        let mut c = c.borrow_mut();
        let running = c.count > 0;
        let too_many = limit >= 0 && c.count >= limit as usize;
        c.count += 1;
        if !too_many {
            if running {
                c.added.push(update);
            } else {
                c.stack.push(update);
            }
        }
        (running, too_many && c.count - 1 == limit as usize)
    });
    if cut {
        level.neighbor_chain_cut(source);
    }
    if !running {
        let _reset = Reset;
        run_updates(level);
    }
}

// Position an update starts from.
fn update_pos(update: &Update) -> Pos {
    match update {
        Update::Simple(p, _) | Update::Multi(p, ..) => *p,
        Update::Full(_, p, ..) => *p,
        Update::Shape(_, _, p, ..) => *p,
    }
}

fn run_updates(level: &mut dyn Level) {
    let watched = level.watches_neighbor_updates();
    loop {
        let next = COLLECTOR.with(|c| {
            let mut c = c.borrow_mut();
            if c.stack.is_empty() && c.added.is_empty() {
                return None;
            }
            let added = std::mem::take(&mut c.added);
            for u in added.into_iter().rev() {
                c.stack.push(u);
            }
            c.stack.pop()
        });
        let Some(mut update) = next else { break };
        if watched {
            for_each_updated(&update, |p| level.neighbor_update_seen(p));
        }
        loop {
            if !run_next(level, &mut update) {
                break;
            }
            if COLLECTOR.with(|c| !c.borrow().added.is_empty()) {
                COLLECTOR.with(|c| c.borrow_mut().stack.push(update));
                break;
            }
        }
    }
}

// Positions an update touches.
fn for_each_updated(update: &Update, mut f: impl FnMut(Pos)) {
    match update {
        Update::Simple(pos, _) | Update::Full(_, pos, ..) | Update::Shape(_, _, pos, ..) => f(*pos),
        Update::Multi(pos, _, skip, _) => {
            for d in Dir::UPDATE_ORDER {
                if Some(d) != *skip {
                    f(offset(*pos, d));
                }
            }
        }
    }
}

// Runs one step of an update.
fn run_next(level: &mut dyn Level, update: &mut Update) -> bool {
    match update {
        Update::Simple(pos, source) => {
            if level.is_loaded(*pos) {
                let state = level.block(*pos);
                if !crate::plugin::physics(*pos, state, *pos) {
                    behaviour(state).neighbor_changed(level, state, *pos, *source, false);
                }
            }
            false
        }
        Update::Full(state, pos, source, moved) => {
            if !crate::plugin::physics(*pos, *state, *pos) {
                behaviour(*state).neighbor_changed(level, *state, *pos, *source, *moved);
            }
            false
        }
        Update::Multi(pos, source, skip, idx) => {
            while *idx < 6 && Some(Dir::UPDATE_ORDER[*idx]) == *skip {
                *idx += 1;
            }
            if *idx >= 6 {
                return false;
            }
            let npos = offset(*pos, Dir::UPDATE_ORDER[*idx]);
            *idx += 1;
            if level.is_loaded(npos) {
                let state = level.block(npos);
                if !crate::plugin::physics(npos, state, *pos) {
                    behaviour(state).neighbor_changed(level, state, npos, *source, false);
                }
            }
            while *idx < 6 && Some(Dir::UPDATE_ORDER[*idx]) == *skip {
                *idx += 1;
            }
            *idx < 6
        }
        Update::Shape(dir, neighbor, pos, neighbor_pos, fl, limit) => {
            if !level.is_loaded(*pos) {
                return false;
            }
            let current = level.block(*pos);
            if *fl & flags::SKIP_SHAPE_UPDATE_ON_WIRE == 0
                || !crate::state::is(current, "minecraft:redstone_wire")
            {
                let new = behaviour(current).update_shape(
                    level,
                    current,
                    *pos,
                    *dir,
                    *neighbor_pos,
                    *neighbor,
                );
                if !plant_stays(current, new, *pos, *dir) {
                    update_or_destroy(level, current, new, *pos, *fl, *limit);
                }
            }
            false
        }
    }
}

// True when a listener keeps a plant that lost its ground.
fn plant_stays(old: u32, new: u32, pos: Pos, dir: Dir) -> bool {
    use magnetite_data::block_data::is_a;
    if !is_air(new) || !crate::plugin::listening(crate::plugin::kinds::BLOCK_PHYSICS) {
        return false;
    }
    // A tall plant without its other half goes in any case.
    is_a(old, "VegetationBlock")
        && (dir.is_horizontal() || !is_a(old, "DoublePlantBlock"))
        && crate::plugin::physics(pos, old, pos)
}

/// Shape updates of the six neighbours after a change.
pub fn update_neighbour_shapes(level: &mut dyn Level, pos: Pos, state: u32, fl: u32, limit: i32) {
    for dir in Dir::SHAPE_ORDER {
        let npos = offset(pos, dir);
        queue(
            level,
            Update::Shape(dir.opposite(), state, npos, pos, fl, limit),
        );
    }
}

/// Applies a shape update result.
pub fn update_or_destroy(level: &mut dyn Level, old: u32, new: u32, pos: Pos, fl: u32, limit: i32) {
    if new == old {
        return;
    }
    if is_air(new) {
        destroy_block(level, pos, fl & flags::SUPPRESS_DROPS == 0, limit);
    } else {
        set_block_limited(level, pos, new, fl & !flags::SUPPRESS_DROPS, limit);
    }
}

/// Breaks a block with particles and optional drops.
pub fn destroy_block(level: &mut dyn Level, pos: Pos, drop: bool, limit: i32) -> bool {
    destroy_block_by(level, pos, drop, None, limit)
}

/// Breaks a block for an entity.
pub fn destroy_block_by(
    level: &mut dyn Level,
    pos: Pos,
    drop: bool,
    by: Option<i32>,
    limit: i32,
) -> bool {
    let state = level.block(pos);
    if is_air(state) {
        return false;
    }
    let remainder = fluid_remainder(state);
    let none = magnetite_protocol::types::ItemStack::empty();
    let how = crate::asks::Destroy {
        effect: state,
        shown: true,
        drop,
        xp: crate::loot::block_xp(level, state, &none),
    };
    let Some(how) = crate::asks::block_destroy(pos, remainder, how) else {
        return false;
    };
    if how.shown {
        let straw = magnetite_data::block_data::is_a(how.effect, "StrawBedBlock");
        let kind = if straw { 2014 } else { 2001 };
        level.level_event(kind, pos, how.effect as i32);
    }
    if how.drop {
        let be = level.block_entity(pos).cloned();
        let params = crate::loot::LootParams {
            be: be.as_ref(),
            entity: by,
            ..Default::default()
        };
        for item in crate::loot::drops_with(level, state, pos, &params) {
            crate::registry::pop_resource(level, pos, item);
        }
        crate::blocks::spawn_after_break(level, state, pos, &none);
        crate::loot::pop_xp(level, pos, how.xp, None);
    }
    let destroyed = set_block_limited(level, pos, remainder, flags::ALL, limit);
    if destroyed {
        crate::sculk::game_event(
            level,
            magnetite_entity::gameevent::GameEvent::BlockDestroy,
            pos,
            by,
            Some(state),
        );
    }
    destroyed
}

/// Queues a shape update of a block from a changed neighbour.
pub fn neighbour_shape_changed(
    level: &mut dyn Level,
    dir: Dir,
    pos: Pos,
    neighbor_pos: Pos,
    neighbor: u32,
    fl: u32,
    limit: i32,
) {
    queue(
        level,
        Update::Shape(dir, neighbor, pos, neighbor_pos, fl, limit),
    );
}

/// Replaces a block with its fluid or air.
pub(crate) fn remove_block(level: &mut dyn Level, pos: Pos, moved: bool) -> bool {
    let remainder = fluid_remainder(level.block(pos));
    let fl = flags::ALL | if moved { flags::MOVE_BY_PISTON } else { 0 };
    set_block(level, pos, remainder, fl)
}

/// Queues a neighbour update with a given state of the target.
pub(crate) fn neighbor_changed_with(
    level: &mut dyn Level,
    state: u32,
    pos: Pos,
    source: u32,
    moved: bool,
) {
    queue(level, Update::Full(state, pos, source, moved));
}

/// Drops the resources of a block without breaking it.
pub(crate) fn drop_resources(level: &mut dyn Level, state: u32, pos: Pos) {
    let be = level.block_entity(pos).cloned();
    for item in crate::registry::drops(level, state, pos, be.as_ref()) {
        crate::registry::pop_resource(level, pos, item);
    }
}

/// Drops what a block gives when another block breaks it.
pub(crate) fn drop_broken(level: &mut dyn Level, state: u32, pos: Pos, source: Pos) {
    let none = magnetite_protocol::types::ItemStack::empty();
    let be = level.block_entity(pos).cloned();
    let drops = crate::registry::drops(level, state, pos, be.as_ref());
    let xp = crate::loot::block_xp(level, state, &none);
    let (drops, xp) = crate::asks::block_broken(pos, source, drops, xp);
    for item in drops {
        crate::registry::pop_resource(level, pos, item);
    }
    crate::blocks::spawn_after_break(level, state, pos, &none);
    crate::loot::pop_xp(level, pos, xp, None);
}
