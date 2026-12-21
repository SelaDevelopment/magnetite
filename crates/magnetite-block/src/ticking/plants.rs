// Crops, saplings, vines, stems, kelp and other growing plants.

#[path = "plants_crops.rs"]
mod plants_crops;
#[path = "plants_grow.rs"]
mod plants_grow;
#[path = "plants_trees.rs"]
mod plants_trees;
#[path = "plants_vines_corals.rs"]
mod plants_vines_corals;

use super::fluid::{FluidState, Kind, fluid_at};
use super::util::{bid, face_center_sturdy, face_sturdy, in_tag, set};
use crate::behaviour::{Behaviour, PlaceContext, behaviour};
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::state::{self, is_air, prop, with, with_flag};
use crate::update::set_block;
use magnetite_data::blocks::collision_boxes;
use magnetite_protocol::types::{Particle, ParticleOptions};
use std::sync::OnceLock;

// Short name of the block of a state.
pub(super) fn short(state: u32) -> &'static str {
    let n = state::name(state);
    n.strip_prefix("minecraft:").unwrap_or(n)
}

pub(super) fn air_at(level: &dyn Level, pos: Pos) -> bool {
    is_air(level.block(pos))
}

pub(super) fn water_at(level: &dyn Level, pos: Pos) -> bool {
    fluid_at(level, pos).is_some_and(|f| f.is_water())
}

pub(super) fn water_source_at(level: &dyn Level, pos: Pos) -> bool {
    fluid_at(level, pos).is_some_and(|f| f.is_water() && f.source)
}

pub(super) fn water_full_at(level: &dyn Level, pos: Pos) -> bool {
    fluid_at(level, pos).is_some_and(|f| f.is_water() && f.amount >= 8)
}

pub(super) fn inside_build(level: &dyn Level, pos: Pos) -> bool {
    level.in_build_height(pos[1])
}

pub(super) fn max_y(level: &dyn Level) -> i32 {
    level.dim_type().max_y()
}

pub(super) fn dn(pos: Pos) -> Pos {
    offset(pos, Dir::Down)
}

pub(super) fn up(pos: Pos) -> Pos {
    offset(pos, Dir::Up)
}

pub(super) fn at(pos: Pos, dx: i32, dy: i32, dz: i32) -> Pos {
    [pos[0] + dx, pos[1] + dy, pos[2] + dz]
}

// Schedules the water tick a waterlogged block needs after a shape update.
pub(super) fn water_tick(level: &mut dyn Level, pos: Pos) {
    let f = FluidState::source(Kind::Water);
    let d = f.tick_delay(level);
    level.schedule_fluid_tick(pos, f.type_id(), d);
}

// Random horizontal direction.
pub(super) fn random_horizontal(level: &mut dyn Level) -> Dir {
    Dir::PLANE[level.next_int(4) as usize]
}

// Fisher Yates shuffle with the vanilla call order.
pub(super) fn shuffle<T>(items: &mut [T], level: &mut dyn Level) {
    let mut i = items.len();
    while i > 1 {
        let j = level.next_int(i as i32) as usize;
        items.swap(i - 1, j);
        i -= 1;
    }
}

// Sets the water state of a placed block from the fluid at its position.
pub(super) fn copy_waterlogged(level: &dyn Level, pos: Pos, st: u32) -> u32 {
    if state::has(st, "waterlogged") {
        with_flag(st, "waterlogged", water_at(level, pos))
    } else {
        st
    }
}

// Places a double plant with both halves.
pub(super) fn place_double(level: &mut dyn Level, base: u32, lower: Pos, fl: u32) {
    let lo = copy_waterlogged(level, lower, with(base, "half", "lower"));
    set_block(level, lower, lo, fl);
    let hi = copy_waterlogged(level, up(lower), with(base, "half", "upper"));
    set_block(level, up(lower), hi, fl);
}

// Face of a state that attaches blocks like vines and lichen.
pub(super) fn can_attach_face(state: u32, towards: Dir) -> bool {
    in_tag(state, "minecraft:leaves") || face_sturdy(state, towards.opposite())
}

// True when the collision shape reaches the top face.
pub(super) fn top_face_nonempty(state: u32) -> bool {
    collision_boxes(state).iter().any(|b| b[4] >= 0.999_999)
}

// First or random horizontal position next to a block where a plant fits.
pub(super) fn spread_pos(level: &mut dyn Level, pos: Pos, place: u32, random: bool) -> Option<Pos> {
    let mut dirs = Dir::PLANE;
    if random {
        shuffle(&mut dirs, level);
    }
    dirs.into_iter()
        .map(|d| offset(pos, d))
        .find(|&np| air_at(level, np) && behaviour(place).can_survive(level, place, np))
}

// What supports a plant.
#[derive(Clone, Copy)]
pub(super) enum Sup {
    Tag(&'static str),
    Seagrass,
    SeaPickle,
    LilyPad,
    Frogspawn,
    CactusFlower,
    SmallDripleaf,
}

pub(super) fn may_place_on(sup: Sup, level: &dyn Level, st: u32, pos: Pos) -> bool {
    match sup {
        Sup::Tag(t) => in_tag(st, t),
        Sup::Seagrass => {
            face_sturdy(st, Dir::Up) && !in_tag(st, "minecraft:cannot_support_seagrass")
        }
        Sup::SeaPickle => top_face_nonempty(st) || face_sturdy(st, Dir::Up),
        Sup::LilyPad => {
            (water_source_at(level, pos) || in_tag(st, "minecraft:supports_lily_pad"))
                && fluid_at(level, up(pos)).is_none()
        }
        Sup::Frogspawn => {
            (water_source_at(level, pos) || in_tag(st, "minecraft:supports_frogspawn"))
                && fluid_at(level, up(pos)).is_none()
        }
        Sup::CactusFlower => {
            in_tag(st, "minecraft:support_override_cactus_flower")
                || face_center_sturdy(st, Dir::Up)
        }
        Sup::SmallDripleaf => {
            in_tag(st, "minecraft:supports_small_dripleaf")
                || water_source_at(level, up(pos)) && in_tag(st, "minecraft:supports_vegetation")
        }
    }
}

// Light at a position without the darkness of night and storms.
pub(super) fn full_light(level: &dyn Level, pos: Pos) -> i32 {
    level.sky_light(pos).max(level.block_light(pos))
}

// Light needed by crops to survive.
pub(super) fn sufficient_light(level: &dyn Level, pos: Pos) -> bool {
    full_light(level, pos) >= 8
}

const VEGETATION: Sup = Sup::Tag("minecraft:supports_vegetation");

// Vegetation blocks that survive on a support and do nothing else.
struct Veg {
    sup: Sup,
    ticks: bool,
}

impl Behaviour for Veg {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        if self.can_survive(level, state, pos) {
            state
        } else {
            0
        }
    }

    fn can_survive(&self, level: &dyn Level, _state: u32, pos: Pos) -> bool {
        let b = dn(pos);
        may_place_on(self.sup, level, level.block(b), b)
    }

    fn is_randomly_ticking(&self, _state: u32) -> bool {
        self.ticks
    }
}

static FLOWER: Veg = Veg {
    sup: VEGETATION,
    ticks: false,
};
// Eyeblossoms open at night and close by day.
static EYEBLOSSOM: Eye = Eye(Veg {
    sup: VEGETATION,
    ticks: true,
});

struct Eye(Veg);

/// Trail color of a flower that opens.
const OPEN_TRAIL: i32 = 16545810;
/// Trail color of a flower that closes.
const CLOSED_TRAIL: i32 = 6250335;

// Whether an eyeblossom wants to be open here.
pub(crate) fn wants_open(level: &dyn Level, pos: Pos, open: bool) -> bool {
    static CHECKS: OnceLock<[serde_json::Value; 2]> = OnceLock::new();
    let checks = CHECKS.get_or_init(|| {
        ["true", "false"].map(
            |v| serde_json::json!({"attribute": "minecraft:gameplay/eyeblossom_open", "value": v}),
        )
    });
    let at = crate::level::center(pos);
    match checks.each_ref().map(|c| level.attribute_check(c, at)) {
        [Some(true), _] => true,
        [_, Some(true)] => false,
        [Some(_), _] => open,
        // A level without its rules only knows the time of day.
        _ => (12600..23401).contains(&level.day_time().rem_euclid(24000)),
    }
}

// The long sound of an eyeblossom that opens or closes.
fn blossom_call(open: bool) -> &'static str {
    if open {
        "minecraft:block.eyeblossom.open_long"
    } else {
        "minecraft:block.eyeblossom.close_long"
    }
}

// The trail an eyeblossom leaves when it opens or closes.
fn blossom_trail(level: &mut dyn Level, pos: Pos, open: bool) {
    let at = crate::level::center(pos);
    let life = 0.5 + level.next_double();
    let drift = [-0.5, 1.0, -0.5].map(|from| level.next_double() + from);
    let trail = ParticleOptions::Trail {
        x: at[0] + drift[0] * life,
        y: at[1] + drift[1] * life,
        z: at[2] + drift[2] * life,
        color: if open { OPEN_TRAIL } else { CLOSED_TRAIL },
        duration: (20.0 * life) as i32,
    };
    let trail = Particle::named("minecraft:trail", trail);
    level.particles(trail, at, 1, [0.0; 3], 0.0);
}

/// Opens or closes the eyeblossom of a pot when its place asks for it.
pub(crate) fn turn_potted_eyeblossom(level: &mut dyn Level, state: u32, pos: Pos) {
    let open = match short(state) {
        "potted_open_eyeblossom" => true,
        "potted_closed_eyeblossom" => false,
        _ => return,
    };
    if wants_open(level, pos, open) == open {
        return;
    }
    let to = if open {
        "minecraft:potted_closed_eyeblossom"
    } else {
        "minecraft:potted_open_eyeblossom"
    };
    set(level, pos, state::default_of(to));
    blossom_trail(level, pos, !open);
    level.sound(crate::level::center(pos), blossom_call(!open), 1.0, 1.0);
}

impl Eye {
    // Opens or closes the flower when its place asks for it.
    fn change(&self, level: &mut dyn Level, state: u32, pos: Pos, long: bool) {
        let open = short(state) == "open_eyeblossom";
        if wants_open(level, pos, open) == open {
            return;
        }
        let to = if open {
            "minecraft:closed_eyeblossom"
        } else {
            "minecraft:open_eyeblossom"
        };
        set(level, pos, state::default_of(to));
        crate::game_event(level, crate::GameEvent::BlockChange, pos, None, Some(state));
        blossom_trail(level, pos, !open);
        let id = bid(state);
        for dx in -3..=3 {
            for dy in -2..=2 {
                for dz in -3..=3 {
                    let n = [pos[0] + dx, pos[1] + dy, pos[2] + dz];
                    if n != pos && level.block(n) == state {
                        let d = ((dx * dx + dy * dy + dz * dz) as f64).sqrt();
                        let lo = (d * 5.0) as i32;
                        let hi = ((d * 10.0) as i32).max(lo);
                        let delay = lo + level.next_int(hi - lo + 1);
                        level.schedule_tick(n, id, delay, 0);
                    }
                }
            }
        }
        let sound = match (open, long) {
            (_, true) => blossom_call(!open),
            (false, false) => "minecraft:block.eyeblossom.open",
            (true, false) => "minecraft:block.eyeblossom.close",
        };
        level.sound(crate::level::center(pos), sound, 1.0, 1.0);
    }
}

impl Behaviour for Eye {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        npos: Pos,
        n: u32,
    ) -> u32 {
        self.0.update_shape(level, state, pos, dir, npos, n)
    }

    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        self.0.can_survive(level, state, pos)
    }

    fn is_randomly_ticking(&self, _state: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        self.change(level, state, pos, true);
    }

    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        self.change(level, state, pos, false);
    }
}
static WITHER_ROSE: Veg = Veg {
    sup: Sup::Tag("minecraft:supports_wither_rose"),
    ticks: false,
};
static BUSH: Veg = Veg {
    sup: VEGETATION,
    ticks: false,
};
static GRASS: Veg = Veg {
    sup: VEGETATION,
    ticks: false,
};
static DRY: Veg = Veg {
    sup: Sup::Tag("minecraft:supports_dry_vegetation"),
    ticks: false,
};
static SHORT_DRY: Veg = Veg {
    sup: Sup::Tag("minecraft:supports_dry_vegetation"),
    ticks: false,
};
static TALL_DRY: Veg = Veg {
    sup: Sup::Tag("minecraft:supports_dry_vegetation"),
    ticks: false,
};
static LILY: Veg = Veg {
    sup: Sup::LilyPad,
    ticks: false,
};
static CACTUS_FLOWER: Veg = Veg {
    sup: Sup::CactusFlower,
    ticks: false,
};
static NETHER_SPROUTS: Veg = Veg {
    sup: Sup::Tag("minecraft:supports_nether_sprouts"),
    ticks: false,
};
static WARPED_ROOTS: Veg = Veg {
    sup: Sup::Tag("minecraft:supports_warped_roots"),
    ticks: false,
};
static CRIMSON_ROOTS: Veg = Veg {
    sup: Sup::Tag("minecraft:supports_crimson_roots"),
    ticks: false,
};

// Double high plants.
#[derive(Clone, Copy, PartialEq, Eq)]
enum D {
    Plain,
    Seagrass,
}

// False when a half of a double plant lost its other half.
pub(super) fn double_keeps(state: u32, dir: Dir, n: u32) -> bool {
    let upper = prop(state, "half") == Some("upper");
    let same_other = bid(n) == bid(state) && prop(n, "half") != prop(state, "half");
    dir.is_horizontal() || upper == (dir == Dir::Up) || same_other
}

struct Dbl {
    sup: Sup,
    kind: D,
}

// The lower half of a tall plant drops nothing when a creative player breaks the upper one.
fn lower_goes_quietly(level: &mut dyn Level, state: u32, pos: Pos, player: i32, creative: bool) {
    if creative && prop(state, "half") == Some("upper") {
        crate::blocks::prevent_bottom_drop(level, state, pos, player);
    }
}

impl Behaviour for Dbl {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let a = up(ctx.pos);
        let above = level.block(a);
        if ctx.pos[1] >= max_y(level) || !behaviour(above).can_be_replaced(above, ctx) {
            return None;
        }
        if self.kind == D::Seagrass && !water_full_at(level, a) {
            return None;
        }
        Some(default)
    }

    fn placed_by(&self, level: &mut dyn Level, state: u32, pos: Pos, _player: Option<i32>) {
        let a = up(pos);
        let hi = copy_waterlogged(level, a, with(state, "half", "upper"));
        set(level, a, hi);
    }

    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        player: i32,
        creative: bool,
    ) {
        lower_goes_quietly(level, state, pos, player, creative);
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        n: u32,
    ) -> u32 {
        if !double_keeps(state, dir, n) || !self.can_survive(level, state, pos) {
            return 0;
        }
        if self.kind == D::Seagrass {
            water_tick(level, pos);
        }
        state
    }

    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        let b = dn(pos);
        let below = level.block(b);
        if prop(state, "half") == Some("upper") {
            return bid(below) == bid(state) && prop(below, "half") == Some("lower");
        }
        may_place_on(self.sup, level, below, b)
            && (self.kind != D::Seagrass || water_full_at(level, pos))
    }
}

static DOUBLE: Dbl = Dbl {
    sup: VEGETATION,
    kind: D::Plain,
};
static TALL_SEAGRASS: Dbl = Dbl {
    sup: Sup::Seagrass,
    kind: D::Seagrass,
};

pub(crate) fn lookup(short: &str) -> Option<&'static dyn Behaviour> {
    Some(match short {
        "dandelion" | "golden_dandelion" | "torchflower" | "poppy" | "blue_orchid" | "allium"
        | "azure_bluet" | "red_tulip" | "orange_tulip" | "white_tulip" | "pink_tulip"
        | "oxeye_daisy" | "cornflower" | "lily_of_the_valley" => &FLOWER,
        "open_eyeblossom" | "closed_eyeblossom" => &EYEBLOSSOM,
        "wither_rose" => &WITHER_ROSE,
        "bush" | "red_shrub" | "firefly_bush" => &BUSH,
        "short_grass" | "fern" => &GRASS,
        "dead_bush" => &DRY,
        "short_dry_grass" => &SHORT_DRY,
        "tall_dry_grass" => &TALL_DRY,
        "lily_pad" => &LILY,
        "cactus_flower" => &CACTUS_FLOWER,
        "nether_sprouts" => &NETHER_SPROUTS,
        "warped_roots" => &WARPED_ROOTS,
        "crimson_roots" => &CRIMSON_ROOTS,
        "tall_grass" | "large_fern" | "pitcher_plant" | "sunflower" | "lilac" | "rose_bush"
        | "peony" => &DOUBLE,
        "tall_seagrass" => &TALL_SEAGRASS,
        _ => {
            return plants_crops::lookup(short)
                .or_else(|| plants_trees::lookup(short))
                .or_else(|| plants_grow::lookup(short))
                .or_else(|| plants_vines_corals::lookup(short));
        }
    })
}

// Bone meal on a vegetation block of this file.
fn bonemeal_veg(level: &mut dyn Level, pos: Pos, st: u32) -> Option<bool> {
    match short(st) {
        "sunflower" | "lilac" | "rose_bush" | "peony" => {
            pop_self(level, pos, st);
            Some(true)
        }
        "bush" | "red_shrub" | "firefly_bush" => {
            let place = state::default_state(st);
            if spread_pos(level, pos, place, false).is_none() {
                return Some(false);
            }
            if let Some(t) = spread_pos(level, pos, place, true) {
                set(level, t, place);
            }
            Some(true)
        }
        "short_dry_grass" => {
            set(level, pos, dflt!("minecraft:tall_dry_grass"));
            Some(true)
        }
        "tall_dry_grass" => {
            let place = dflt!("minecraft:short_dry_grass");
            let valid = spread_pos(level, pos, place, false).is_some();
            if valid && let Some(t) = spread_pos(level, pos, place, true) {
                set(level, t, place);
            }
            Some(valid)
        }
        "short_grass" | "fern" => {
            let grown = if short(st) == "fern" {
                dflt!("minecraft:large_fern")
            } else {
                dflt!("minecraft:tall_grass")
            };
            let valid = behaviour(grown).can_survive(level, grown, pos)
                && air_at(level, up(pos))
                && inside_build(level, up(pos));
            if valid {
                place_double(level, grown, pos, flags::CLIENTS);
            }
            Some(valid)
        }
        _ => None,
    }
}

// Drops the block item of a tall flower used up by bone meal.
fn pop_self(level: &mut dyn Level, pos: Pos, st: u32) {
    if let Some(item) = magnetite_data::block_data::item(st) {
        super::util::pop(level, pos, super::util::stack(item, 1));
    }
}

/// Bone meal on a plant block.
pub(crate) fn bonemeal(level: &mut dyn Level, pos: Pos, state: u32) -> Option<bool> {
    bonemeal_veg(level, pos, state)
        .or_else(|| plants_crops::bonemeal(level, pos, state))
        .or_else(|| plants_trees::bonemeal(level, pos, state))
        .or_else(|| plants_grow::bonemeal(level, pos, state))
        .or_else(|| plants_vines_corals::bonemeal(level, pos, state))
}

#[cfg(test)]
#[path = "plants_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "pick_tests.rs"]
mod pick_tests;
