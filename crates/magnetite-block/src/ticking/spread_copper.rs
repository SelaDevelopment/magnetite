// Copper that oxidises over time.

use crate::behaviour::{Behaviour, PlaceContext, Plain, UseContext, UseResult};
use crate::level::{Dir, EntityRef, Level, Pos, flags};
use crate::plugin::Who;
use crate::state::{self, copy_props, default_of};
use crate::ticking::util::{set, shift};
use magnetite_world::BlockEntity;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

// Block families that weather.
const FAMILIES: [&str; 15] = [
    "copper_block",
    "cut_copper",
    "chiseled_copper",
    "cut_copper_slab",
    "cut_copper_stairs",
    "copper_door",
    "copper_trapdoor",
    "copper_bars",
    "copper_grate",
    "copper_bulb",
    "copper_lantern",
    "copper_chest",
    "copper_golem_statue",
    "lightning_rod",
    "copper_chain",
];

type Stage = (u8, Option<&'static str>);

// Age and next block name of every weathering block by short name.
fn stages() -> &'static HashMap<&'static str, Stage> {
    static T: OnceLock<HashMap<&'static str, Stage>> = OnceLock::new();
    T.get_or_init(|| {
        let mut m = HashMap::new();
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        for f in FAMILIES {
            let base = if f == "copper_block" { "copper" } else { f };
            let names = [
                f,
                leak(format!("exposed_{base}")),
                leak(format!("weathered_{base}")),
                leak(format!("oxidized_{base}")),
            ];
            for (i, n) in names.into_iter().enumerate() {
                if magnetite_data::registries::BLOCK
                    .id(&format!("minecraft:{n}"))
                    .is_some()
                {
                    m.insert(n, (i as u8, names.get(i + 1).copied()));
                }
            }
        }
        m
    })
}

// The same block one or more stages younger.
fn younger(state: u32, stages_back: u8) -> Option<u32> {
    let (age, _) = stage_of(state)?;
    let base = state::name(state).strip_prefix("minecraft:")?;
    let target = age.checked_sub(stages_back)?;
    let names = stages();
    let family = |n: &str| {
        let n = ["exposed_", "weathered_", "oxidized_"]
            .iter()
            .find_map(|p| n.strip_prefix(p))
            .unwrap_or(n);
        if n == "copper" { "copper_block" } else { n }.to_owned()
    };
    let found = names
        .iter()
        .find(|(n, s)| s.0 == target && family(n) == family(base))?;
    let next = default_of(&format!("minecraft:{}", found.0));
    Some(copy_props(state, next))
}

/// Lightning takes the patina off the copper it struck and some around it.
pub fn lightning_cleans(level: &mut dyn Level, struck: Pos, bolt: Who<'_>) {
    let s = level.block(struck);
    let stage = stage_of(s);
    if stage.is_none() && !state::name(s).starts_with("minecraft:waxed_") {
        return;
    }
    if let Some(fresh) = stage.and_then(|(age, _)| younger(s, age)) {
        clean(level, struck, fresh, bolt);
    }
    for _ in 0..level.next_int(3) + 3 {
        let mut at = struck;
        for _ in 0..=level.next_int(8) {
            let Some(next) = cleaning_step(level, at, bolt) else {
                break;
            };
            at = next;
        }
    }
}

// Sets cleaner copper when plugins let the bolt change the block.
fn clean(level: &mut dyn Level, pos: Pos, state: u32, bolt: Who<'_>) {
    if !crate::plugin::entity_change_block(bolt, pos, state) {
        set(level, pos, state);
    }
}

// Cleans one copper block next to a position.
fn cleaning_step(level: &mut dyn Level, at: Pos, bolt: Who<'_>) -> Option<Pos> {
    for _ in 0..10 {
        let p = at.map(|c| c + level.next_int(3) - 1);
        let s = level.block(p);
        if stage_of(s).is_none() {
            continue;
        }
        if let Some(prev) = younger(s, 1) {
            clean(level, p, prev, bolt);
        }
        level.level_event(3002, p, -1);
        return Some(p);
    }
    None
}

fn stage_of(state: u32) -> Option<Stage> {
    let n = state::name(state);
    stages()
        .get(n.strip_prefix("minecraft:").unwrap_or(n))
        .copied()
}

pub(super) fn lookup(short: &str) -> Option<&'static dyn Behaviour> {
    static CACHE: OnceLock<Mutex<HashMap<String, &'static Copper>>> = OnceLock::new();
    stages().get(short)?;
    let mut cache = CACHE.get_or_init(Default::default).lock().ok()?;
    let c = cache.entry(short.to_owned()).or_insert_with(|| {
        let full = format!("minecraft:{short}");
        let base = crate::blocks::lookup(&full).unwrap_or(&Plain);
        let kind = match short {
            s if s.ends_with("_door") => Kind::Door,
            s if s.ends_with("_chest") => Kind::Chest,
            _ => Kind::Other,
        };
        Box::leak(Box::new(Copper { base, kind }))
    });
    Some(*c)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Door,
    Chest,
    Other,
}

// A weathering block.
struct Copper {
    base: &'static dyn Behaviour,
    kind: Kind,
}

/// Oxidation step of a weathering copper block with the vanilla neighbour rule.
fn change_over_time(level: &mut dyn Level, state: u32, pos: Pos) {
    if level.next_float() >= 0.056_888_89 {
        return;
    }
    let Some((age, Some(next))) = stage_of(state) else {
        return;
    };
    let (mut same, mut older) = (0, 0);
    for dx in -4i32..=4 {
        for dy in -4i32..=4 {
            for dz in -4i32..=4 {
                if dx.abs() + dy.abs() + dz.abs() > 4 || (dx, dy, dz) == (0, 0, 0) {
                    continue;
                }
                if let Some((a, _)) = stage_of(level.block(shift(pos, [dx, dy, dz]))) {
                    if a < age {
                        return;
                    }
                    if a > age {
                        older += 1;
                    } else {
                        same += 1;
                    }
                }
            }
        }
    }
    let chance = (older + 1) as f32 / (older + same + 1) as f32;
    let modifier = if age == 0 { 0.75 } else { 1.0 };
    if level.next_float() < chance * chance * modifier {
        let weathered = copy_props(state, default_of(&format!("minecraft:{next}")));
        let forms = crate::plugin::kinds::BLOCK_FORM;
        crate::plugin::set_if(level, forms, pos, weathered, flags::ALL);
    }
}

impl Behaviour for Copper {
    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        match self.kind {
            Kind::Door if state::prop(state, "half") != Some("lower") => {}
            Kind::Chest if state::prop(state, "type") == Some("right") => {}
            // It keeps its age while someone looks inside.
            Kind::Chest if level.container_open(pos) => {}
            _ => change_over_time(level, state, pos),
        }
    }

    fn is_randomly_ticking(&self, state: u32) -> bool {
        matches!(stage_of(state), Some((_, Some(_))))
    }

    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        self.base.placement_state(level, ctx, default)
    }

    fn can_be_replaced(&self, state: u32, ctx: &PlaceContext) -> bool {
        self.base.can_be_replaced(state, ctx)
    }

    fn pre_remove(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        self.base.pre_remove(level, state, pos)
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        neighbor_pos: Pos,
        neighbor: u32,
    ) -> u32 {
        self.base
            .update_shape(level, state, pos, dir, neighbor_pos, neighbor)
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        source: u32,
        moved: bool,
    ) {
        self.base.neighbor_changed(level, state, pos, source, moved)
    }

    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, old: u32, moved: bool) {
        self.base.on_place(level, state, pos, old, moved)
    }

    fn affect_neighbors_after_removal(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        moved: bool,
    ) {
        self.base
            .affect_neighbors_after_removal(level, state, pos, moved)
    }

    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        player: i32,
        creative: bool,
    ) {
        self.base
            .player_will_destroy(level, state, pos, player, creative)
    }

    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        self.base.tick(level, state, pos)
    }

    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        self.base.can_survive(level, state, pos)
    }

    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        self.base.use_without_item(level, state, pos, ctx)
    }

    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        self.base.use_item_on(level, state, pos, ctx)
    }

    fn attack(&self, level: &mut dyn Level, state: u32, pos: Pos, player: i32) {
        self.base.attack(level, state, pos, player)
    }

    fn triggered_event(&self, level: &mut dyn Level, state: u32, pos: Pos, b0: u8, b1: u8) -> bool {
        self.base.triggered_event(level, state, pos, b0, b1)
    }

    fn is_signal_source(&self, state: u32) -> bool {
        self.base.is_signal_source(state)
    }

    fn signal(&self, level: &dyn Level, state: u32, pos: Pos, dir: Dir) -> i32 {
        self.base.signal(level, state, pos, dir)
    }

    fn direct_signal(&self, level: &dyn Level, state: u32, pos: Pos, dir: Dir) -> i32 {
        self.base.direct_signal(level, state, pos, dir)
    }

    fn analog_output(&self, level: &dyn Level, state: u32, pos: Pos) -> Option<i32> {
        self.base.analog_output(level, state, pos)
    }

    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        self.base.new_block_entity(state)
    }

    fn update_indirect_neighbour_shapes(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        flags: u32,
        limit: i32,
    ) {
        self.base
            .update_indirect_neighbour_shapes(level, state, pos, flags, limit)
    }

    fn placed_by(&self, level: &mut dyn Level, state: u32, pos: Pos, player: Option<i32>) {
        self.base.placed_by(level, state, pos, player)
    }

    fn is_entity_sensitive(&self, state: u32) -> bool {
        self.base.is_entity_sensitive(state)
    }

    fn entity_inside(&self, level: &mut dyn Level, state: u32, pos: Pos, entity: &EntityRef) {
        self.base.entity_inside(level, state, pos, entity)
    }

    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        hit: [f64; 3],
        face: Dir,
        shot: &crate::Shot<'_>,
    ) {
        self.base.projectile_hit(level, state, pos, hit, face, shot)
    }

    fn wire_connects(&self, state: u32, dir: Option<Dir>) -> bool {
        self.base.wire_connects(state, dir)
    }
}
