// Growing plants, kelp, vines of the nether and caves.

use super::{air_at, at, dn, full_light, inside_build, max_y, short, up, water_at, water_tick};
use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::plugin::kinds::BLOCK_GROW;
use crate::plugin::{set_if, spread, spread_if};
use crate::state::{self, default_of, flag, int, prop, with, with_flag, with_int};
use crate::ticking::fluid::{fluid_at, is_liquid_block};
use crate::ticking::util::{bid, destroy, face_sturdy, in_tag, set};
use crate::update::set_block;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Gk {
    Kelp,
    Nether,
    Cave,
}

// Kelp, twisting vines, weeping vines and cave vines in head and body form.
struct Grow {
    head: &'static str,
    body: &'static str,
    is_head: bool,
    dir: Dir,
    fluid: bool,
    prob: f64,
    kind: Gk,
}

impl Grow {
    fn is_head_block(&self, st: u32) -> bool {
        state::name(st) == self.head
    }

    fn is_plant(&self, st: u32) -> bool {
        state::name(st) == self.head || state::name(st) == self.body
    }

    fn can_attach(&self, st: u32) -> bool {
        self.kind != Gk::Kelp || !in_tag(st, "minecraft:cannot_support_kelp")
    }

    fn can_grow_into(&self, st: u32) -> bool {
        if self.kind == Gk::Kelp {
            state::is(st, "water")
        } else {
            state::is_air(st)
        }
    }

    // New head state with a random age.
    fn new_head(&self, level: &mut dyn Level) -> u32 {
        with_int(default_of(self.head), "age", level.next_int(25))
    }

    fn body_from_head(&self, head: u32) -> u32 {
        let body = default_of(self.body);
        if self.kind == Gk::Cave {
            with_flag(body, "berries", flag(head, "berries"))
        } else {
            body
        }
    }

    fn head_from_body(&self, level: &mut dyn Level, body: u32) -> u32 {
        let head = self.new_head(level);
        if self.kind == Gk::Cave {
            with_flag(head, "berries", flag(body, "berries"))
        } else {
            head
        }
    }

    fn blocks_to_grow(&self, level: &mut dyn Level) -> i32 {
        if self.kind != Gk::Nether {
            return 1;
        }
        let mut p = 1.0;
        let mut count = 0;
        while level.next_double() < p {
            p *= 0.826;
            count += 1;
        }
        count
    }

    // Position of the head above a body block when the body leads to one.
    fn head_pos(&self, level: &dyn Level, pos: Pos) -> Option<Pos> {
        let mut p = pos;
        loop {
            p = offset(p, self.dir);
            let s = level.block(p);
            if state::name(s) != self.body {
                return self.is_head_block(s).then_some(p);
            }
        }
    }

    fn grow_head(&self, level: &mut dyn Level, pos: Pos, st: u32) {
        let mut forward = offset(pos, self.dir);
        let mut next_age = (int(st, "age") + 1).min(25);
        let n = self.blocks_to_grow(level);
        let mut i = 0;
        while i < n && self.can_grow_into(level.block(forward)) && inside_build(level, forward) {
            set(level, forward, with_int(st, "age", next_age));
            forward = offset(forward, self.dir);
            next_age = (next_age + 1).min(25);
            i += 1;
        }
    }
}

impl Behaviour for Grow {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        if self.kind == Gk::Kelp {
            let f = fluid_at(level, ctx.pos)?;
            if !f.is_water() || f.amount < 8 {
                return None;
            }
        }
        let n = level.block(offset(ctx.pos, self.dir));
        if self.is_plant(n) {
            return Some(default_of(self.body));
        }
        if !self.is_head {
            return Some(default);
        }
        let seed = (ctx.pos[0].wrapping_mul(3129871) ^ ctx.pos[2].wrapping_mul(116129781)) as i64
            ^ level.game_time()
            ^ ctx.pos[1] as i64;
        Some(with_int(default, "age", seed.rem_euclid(25) as i32))
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        n: u32,
    ) -> u32 {
        if dir == self.dir.opposite() && !self.can_survive(level, st, pos) {
            level.schedule_tick(pos, bid(st), 1, 0);
        }
        if self.is_head {
            if dir == self.dir.opposite()
                && self.can_survive(level, st, pos)
                && self.is_plant(level.block(offset(pos, self.dir)))
            {
                return self.body_from_head(st);
            }
            if dir != self.dir || !self.is_plant(n) {
                if self.fluid {
                    water_tick(level, pos);
                }
                return st;
            }
            return self.body_from_head(st);
        }
        if dir == self.dir && !self.is_plant(n) {
            return self.head_from_body(level, st);
        }
        if self.fluid {
            water_tick(level, pos);
        }
        st
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        let attached = level.block(offset(pos, self.dir.opposite()));
        self.can_attach(attached) && (self.is_plant(attached) || face_sturdy(attached, self.dir))
    }

    fn tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if !self.can_survive(level, st, pos) {
            destroy(level, pos);
        }
    }

    fn is_randomly_ticking(&self, st: u32) -> bool {
        self.is_head && int(st, "age") < 25
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if int(st, "age") < 25 && level.next_double() < self.prob {
            let g = offset(pos, self.dir);
            if self.can_grow_into(level.block(g)) {
                let mut s = with_int(st, "age", int(st, "age") + 1);
                if self.kind == Gk::Cave {
                    s = with_flag(s, "berries", level.next_float() < 0.11);
                }
                spread_if(level, g, pos, s, flags::ALL);
            }
        }
    }

    fn use_without_item(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        ctx: &mut crate::behaviour::UseContext,
    ) -> crate::behaviour::UseResult {
        if self.kind != Gk::Cave || !flag(st, "berries") {
            return crate::behaviour::UseResult::Pass;
        }
        let picked = with_flag(st, "berries", false);
        if crate::plugin::player_change_block(ctx.player, pos, picked) {
            return crate::behaviour::UseResult::Success;
        }
        super::plants_crops::pick(
            level,
            pos,
            st,
            ("cave_vine", "cave_vines"),
            picked,
            (ctx.player, ctx.hand),
        )
    }
}

macro_rules! grow {
    ($n:ident, $head:literal, $body:literal, $is_head:expr, $dir:expr, $fluid:expr, $prob:expr, $kind:expr) => {
        static $n: Grow = Grow {
            head: concat!("minecraft:", $head),
            body: concat!("minecraft:", $body),
            is_head: $is_head,
            dir: $dir,
            fluid: $fluid,
            prob: $prob,
            kind: $kind,
        };
    };
}
grow!(
    KELP,
    "kelp",
    "kelp_plant",
    true,
    Dir::Up,
    true,
    0.14,
    Gk::Kelp
);
grow!(
    KELP_PLANT,
    "kelp",
    "kelp_plant",
    false,
    Dir::Up,
    true,
    0.14,
    Gk::Kelp
);
grow!(
    TWISTING,
    "twisting_vines",
    "twisting_vines_plant",
    true,
    Dir::Up,
    false,
    0.1,
    Gk::Nether
);
grow!(
    TWISTING_PLANT,
    "twisting_vines",
    "twisting_vines_plant",
    false,
    Dir::Up,
    false,
    0.1,
    Gk::Nether
);
grow!(
    WEEPING,
    "weeping_vines",
    "weeping_vines_plant",
    true,
    Dir::Down,
    false,
    0.1,
    Gk::Nether
);
grow!(
    WEEPING_PLANT,
    "weeping_vines",
    "weeping_vines_plant",
    false,
    Dir::Down,
    false,
    0.1,
    Gk::Nether
);
grow!(
    CAVE,
    "cave_vines",
    "cave_vines_plant",
    true,
    Dir::Down,
    false,
    0.1,
    Gk::Cave
);
grow!(
    CAVE_PLANT,
    "cave_vines",
    "cave_vines_plant",
    false,
    Dir::Down,
    false,
    0.1,
    Gk::Cave
);

fn grow_of(name: &str) -> Option<&'static Grow> {
    Some(match name {
        "kelp" => &KELP,
        "kelp_plant" => &KELP_PLANT,
        "twisting_vines" => &TWISTING,
        "twisting_vines_plant" => &TWISTING_PLANT,
        "weeping_vines" => &WEEPING,
        "weeping_vines_plant" => &WEEPING_PLANT,
        "cave_vines" => &CAVE,
        "cave_vines_plant" => &CAVE_PLANT,
        _ => return None,
    })
}

// The cactus.
struct Cactus;

impl Behaviour for Cactus {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _d: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if !self.can_survive(level, st, pos) {
            level.schedule_tick(pos, bid(st), 1, 0);
        }
        st
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        for d in Dir::PLANE {
            let p = offset(pos, d);
            let n = level.block(p);
            let lava = fluid_at(level, p).is_some_and(|f| !f.is_water());
            if magnetite_data::blocks::is_solid(n) || lava {
                return false;
            }
        }
        let below = level.block(dn(pos));
        (bid(below) == bid(st) || in_tag(below, "minecraft:supports_cactus"))
            && !is_liquid_block(level.block(up(pos)))
    }

    fn tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if !self.can_survive(level, st, pos) {
            destroy(level, pos);
        }
    }

    fn is_randomly_ticking(&self, _st: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        let above = up(pos);
        if !air_at(level, above) {
            return;
        }
        let mut height = 1;
        let age = int(st, "age");
        while bid(level.block(at(pos, 0, -height, 0))) == bid(st) {
            height += 1;
            if height == 3 && age == 15 {
                return;
            }
        }
        let skip = flags::SKIP_BLOCK_ENTITY_SIDEEFFECTS | flags::INVISIBLE;
        if age == 8 && self.can_survive(level, dflt!("minecraft:cactus"), above) {
            let chance = if height >= 3 { 0.25 } else { 0.1 };
            if level.next_double() <= chance {
                let flower = dflt!("minecraft:cactus_flower");
                set_if(level, BLOCK_GROW, above, flower, flags::ALL);
            }
        } else if age == 15 && height < 3 {
            // A cancelled grow event keeps the age.
            if set_if(
                level,
                BLOCK_GROW,
                above,
                dflt!("minecraft:cactus"),
                flags::ALL,
            ) {
                set_block(level, pos, with_int(st, "age", 0), skip);
            }
        }
        if age < 15 {
            set_block(level, pos, with_int(st, "age", age + 1), skip);
        }
    }
}

static CACTUS: Cactus = Cactus;

// Sugar cane.
struct Cane;

impl Behaviour for Cane {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _d: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if !self.can_survive(level, st, pos) {
            level.schedule_tick(pos, bid(st), 1, 0);
        }
        st
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        let b = dn(pos);
        let below = level.block(b);
        if bid(below) == bid(st) {
            return true;
        }
        if !in_tag(below, "minecraft:supports_sugar_cane") {
            return false;
        }
        Dir::PLANE.iter().any(|&d| {
            let p = offset(b, d);
            water_at(level, p) || in_tag(level.block(p), "minecraft:supports_sugar_cane_adjacently")
        })
    }

    fn tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if !self.can_survive(level, st, pos) {
            destroy(level, pos);
        }
    }

    fn is_randomly_ticking(&self, _st: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if !air_at(level, up(pos)) {
            return;
        }
        let mut height = 1;
        while bid(level.block(at(pos, 0, -height, 0))) == bid(st) {
            height += 1;
        }
        if height >= 3 {
            return;
        }
        let age = int(st, "age");
        let skip = flags::SKIP_BLOCK_ENTITY_SIDEEFFECTS | flags::INVISIBLE;
        if age == 15 {
            let cane = dflt!("minecraft:sugar_cane");
            if set_if(level, BLOCK_GROW, up(pos), cane, flags::ALL) {
                set_block(level, pos, with_int(st, "age", 0), skip);
            }
        } else {
            set_block(level, pos, with_int(st, "age", age + 1), skip);
        }
    }
}

static CANE: Cane = Cane;

fn is_bamboo(st: u32) -> bool {
    state::is(st, "bamboo")
}

fn bamboo_support(st: u32) -> bool {
    in_tag(st, "minecraft:supports_bamboo")
}

// Places the next bamboo block of a stalk.
fn sapling_grow(level: &mut dyn Level, pos: Pos) {
    let s = with(dflt!("minecraft:bamboo"), "leaves", "small");
    spread_if(level, up(pos), pos, s, flags::ALL);
}

struct BambooSapling;

impl Behaviour for BambooSapling {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        n: u32,
    ) -> u32 {
        if !self.can_survive(level, st, pos) {
            0
        } else if dir == Dir::Up && is_bamboo(n) {
            dflt!("minecraft:bamboo")
        } else {
            st
        }
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        bamboo_support(level.block(dn(pos)))
    }

    fn is_randomly_ticking(&self, _st: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, _st: u32, pos: Pos) {
        if level.next_int(3) == 0 && air_at(level, up(pos)) && full_light(level, up(pos)) >= 9 {
            sapling_grow(level, pos);
        }
    }
}

static BAMBOO_SAPLING: BambooSapling = BambooSapling;

fn bamboo_height_above(level: &dyn Level, pos: Pos) -> i32 {
    let mut h = 0;
    while h < 16 && is_bamboo(level.block(at(pos, 0, h + 1, 0))) {
        h += 1;
    }
    h
}

fn bamboo_height_below(level: &dyn Level, pos: Pos) -> i32 {
    let mut h = 0;
    while h < 16 && is_bamboo(level.block(at(pos, 0, -(h + 1), 0))) {
        h += 1;
    }
    h
}

// Grows one bamboo block on top of a stalk.
fn grow_bamboo(level: &mut dyn Level, st: u32, pos: Pos, height: i32) {
    let below = level.block(dn(pos));
    let two_pos = at(pos, 0, -2, 0);
    let two = level.block(two_pos);
    let mut leaves = "none";
    let mut shift = false;
    if height >= 1 {
        if !is_bamboo(below) || prop(below, "leaves") == Some("none") {
            leaves = "small";
        } else {
            leaves = "large";
            shift = is_bamboo(two);
        }
    }
    let age = if int(st, "age") != 1 && !is_bamboo(two) {
        0
    } else {
        1
    };
    let stage = if (height < 11 || level.next_float() >= 0.25) && height != 15 {
        0
    } else {
        1
    };
    let s = with_int(
        with(dflt!("minecraft:bamboo"), "leaves", leaves),
        "age",
        age,
    );
    // The leaves below only move when the spread event allows the new block.
    let Some(s) = spread(up(pos), pos, with_int(s, "stage", stage)) else {
        return;
    };
    if shift {
        set(level, dn(pos), with(below, "leaves", "small"));
        set(level, two_pos, with(two, "leaves", "none"));
    }
    set(level, up(pos), s);
}

struct Bamboo;

impl Behaviour for Bamboo {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        if fluid_at(level, ctx.pos).is_some() {
            return None;
        }
        let below = level.block(dn(ctx.pos));
        if !bamboo_support(below) {
            return None;
        }
        if state::is(below, "bamboo_sapling") {
            return Some(with_int(default, "age", 0));
        }
        if is_bamboo(below) {
            return Some(with_int(default, "age", i32::from(int(below, "age") > 0)));
        }
        let above = level.block(up(ctx.pos));
        Some(if is_bamboo(above) {
            with_int(default, "age", int(above, "age"))
        } else {
            dflt!("minecraft:bamboo_sapling")
        })
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        n: u32,
    ) -> u32 {
        if !self.can_survive(level, st, pos) {
            level.schedule_tick(pos, bid(st), 1, 0);
        }
        if dir == Dir::Up && is_bamboo(n) && int(n, "age") > int(st, "age") {
            with_int(st, "age", int(st, "age") + 1)
        } else {
            st
        }
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        bamboo_support(level.block(dn(pos)))
    }

    fn tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if !self.can_survive(level, st, pos) {
            destroy(level, pos);
        }
    }

    fn is_randomly_ticking(&self, st: u32) -> bool {
        int(st, "stage") == 0
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if int(st, "stage") == 0
            && level.next_int(3) == 0
            && air_at(level, up(pos))
            && full_light(level, up(pos)) >= 9
        {
            let height = bamboo_height_below(level, pos) + 1;
            if height < 16 {
                grow_bamboo(level, st, pos, height);
            }
        }
    }
}

static BAMBOO: Bamboo = Bamboo;

// Bone meal on bamboo.
fn bamboo_bonemeal(level: &mut dyn Level, pos: Pos) -> bool {
    let mut above = bamboo_height_above(level, pos);
    let below = bamboo_height_below(level, pos);
    let growth = at(pos, 0, above + 1, 0);
    let valid = above + below + 1 < 16
        && int(level.block(at(pos, 0, above, 0)), "stage") != 1
        && inside_build(level, growth)
        && air_at(level, growth);
    if !valid {
        return false;
    }
    let mut total = above + below + 1;
    let mut left = 1 + level.next_int(2);
    while left > 0 {
        left -= 1;
        let top = at(pos, 0, above, 0);
        let top_state = level.block(top);
        let g = up(top);
        if total >= 16
            || int(top_state, "stage") == 1
            || !air_at(level, g)
            || !inside_build(level, g)
        {
            break;
        }
        grow_bamboo(level, top_state, top, total);
        above += 1;
        total += 1;
    }
    true
}

// Block faces the chorus plant connects to.
fn chorus_connections(level: &dyn Level, pos: Pos, base: u32) -> u32 {
    let mut s = base;
    for d in Dir::ALL {
        let n = level.block(offset(pos, d));
        let mut c = bid(n) == bid(base) || state::is(n, "chorus_flower");
        if d == Dir::Down {
            c = c || in_tag(n, "minecraft:supports_chorus_plant");
        }
        s = with_flag(s, d.name(), c);
    }
    s
}

fn all_neighbors_empty(level: &dyn Level, pos: Pos, ignore: Option<Dir>) -> bool {
    Dir::PLANE
        .iter()
        .all(|&d| Some(d) == ignore || air_at(level, offset(pos, d)))
}

struct ChorusFlower;

impl ChorusFlower {
    fn flower(age: i32) -> u32 {
        with_int(dflt!("minecraft:chorus_flower"), "age", age)
    }

    fn place_flower(level: &mut dyn Level, pos: Pos, state: u32, event: i32) {
        set_block(level, pos, state, flags::CLIENTS);
        level.level_event(event, pos, 0);
    }

    // A dead flower is a grow event in Paper.
    fn die(level: &mut dyn Level, pos: Pos) {
        if let Some(dead) = crate::plugin::change(BLOCK_GROW, pos, Self::flower(5)) {
            Self::place_flower(level, pos, dead, 1034);
        }
    }
}

impl Behaviour for ChorusFlower {
    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _hit: [f64; 3],
        _face: Dir,
        shot: &crate::Shot<'_>,
    ) {
        if shot.breaks(pos, st) {
            crate::update::destroy_block_by(level, pos, true, shot.id, flags::LIMIT);
        }
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if dir != Dir::Up && !self.can_survive(level, st, pos) {
            level.schedule_tick(pos, bid(st), 1, 0);
        }
        st
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        let below = level.block(dn(pos));
        if state::is(below, "chorus_plant") || in_tag(below, "minecraft:supports_chorus_flower") {
            return true;
        }
        if !state::is_air(below) {
            return false;
        }
        let mut one = false;
        for d in Dir::PLANE {
            let n = level.block(offset(pos, d));
            if state::is(n, "chorus_plant") {
                if one {
                    return false;
                }
                one = true;
            } else if !state::is_air(n) {
                return false;
            }
        }
        one
    }

    fn tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if !self.can_survive(level, st, pos) {
            destroy(level, pos);
        }
    }

    fn is_randomly_ticking(&self, st: u32) -> bool {
        int(st, "age") < 5
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        let above = up(pos);
        if !air_at(level, above) || above[1] > max_y(level) {
            return;
        }
        let age = int(st, "age");
        if age >= 5 {
            return;
        }
        let mut grow_up = false;
        let mut on_support = false;
        let below = level.block(dn(pos));
        if in_tag(below, "minecraft:supports_chorus_flower") {
            grow_up = true;
        } else if state::is(below, "chorus_plant") {
            let mut height = 1;
            for _ in 0..4 {
                let t = level.block(at(pos, 0, -(height + 1), 0));
                if !state::is(t, "chorus_plant") {
                    if in_tag(t, "minecraft:supports_chorus_flower") {
                        on_support = true;
                    }
                    break;
                }
                height += 1;
            }
            if height < 2 || height <= level.next_int(if on_support { 5 } else { 4 }) {
                grow_up = true;
            }
        } else if state::is_air(below) {
            grow_up = true;
        }
        let plant = dflt!("minecraft:chorus_plant");
        if grow_up && all_neighbors_empty(level, above, None) && air_at(level, at(pos, 0, 2, 0)) {
            if let Some(flower) = spread(above, pos, Self::flower(age)) {
                let s = chorus_connections(level, pos, plant);
                set_block(level, pos, s, flags::CLIENTS);
                Self::place_flower(level, above, flower, 1033);
            }
        } else if age < 4 {
            let mut attempts = level.next_int(4);
            if on_support {
                attempts += 1;
            }
            let mut created = false;
            for _ in 0..attempts {
                let d = super::random_horizontal(level);
                let target = offset(pos, d);
                if air_at(level, target)
                    && air_at(level, dn(target))
                    && all_neighbors_empty(level, target, Some(d.opposite()))
                    && let Some(flower) = spread(target, pos, Self::flower(age + 1))
                {
                    Self::place_flower(level, target, flower, 1033);
                    created = true;
                }
            }
            if created {
                let s = chorus_connections(level, pos, plant);
                set_block(level, pos, s, flags::CLIENTS);
            } else {
                Self::die(level, pos);
            }
        } else {
            Self::die(level, pos);
        }
    }
}

static CHORUS_FLOWER: ChorusFlower = ChorusFlower;

struct ChorusPlant;

impl Behaviour for ChorusPlant {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(chorus_connections(level, ctx.pos, default))
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        n: u32,
    ) -> u32 {
        if !self.can_survive(level, st, pos) {
            level.schedule_tick(pos, bid(st), 1, 0);
            return st;
        }
        let connect = bid(n) == bid(st)
            || state::is(n, "chorus_flower")
            || dir == Dir::Down && in_tag(n, "minecraft:supports_chorus_plant");
        with_flag(st, dir.name(), connect)
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        let below = level.block(dn(pos));
        let between = !state::is_air(level.block(up(pos))) && !state::is_air(below);
        for d in Dir::PLANE {
            let np = offset(pos, d);
            if bid(level.block(np)) == bid(st) {
                if between {
                    return false;
                }
                let b = level.block(dn(np));
                if bid(b) == bid(st) || in_tag(b, "minecraft:supports_chorus_plant") {
                    return true;
                }
            }
        }
        bid(below) == bid(st) || in_tag(below, "minecraft:supports_chorus_plant")
    }

    fn tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if !self.can_survive(level, st, pos) {
            destroy(level, pos);
        }
    }
}

static CHORUS_PLANT: ChorusPlant = ChorusPlant;

pub(super) fn lookup(short: &str) -> Option<&'static dyn Behaviour> {
    if let Some(g) = grow_of(short) {
        return Some(g);
    }
    Some(match short {
        "cactus" => &CACTUS,
        "sugar_cane" => &CANE,
        "bamboo_sapling" => &BAMBOO_SAPLING,
        "bamboo" => &BAMBOO,
        "chorus_flower" => &CHORUS_FLOWER,
        "chorus_plant" => &CHORUS_PLANT,
        _ => return None,
    })
}

pub(super) fn bonemeal(level: &mut dyn Level, pos: Pos, st: u32) -> Option<bool> {
    let name = short(st);
    if let Some(g) = grow_of(name) {
        if g.kind == Gk::Cave {
            let valid = !flag(st, "berries");
            if valid {
                set_block(level, pos, with_flag(st, "berries", true), flags::CLIENTS);
            }
            return Some(valid);
        }
        let (head_pos, head) = if g.is_head {
            (Some(pos), st)
        } else {
            let hp = g.head_pos(level, pos);
            (hp, hp.map_or(0, |p| level.block(p)))
        };
        let Some(hp) = head_pos else {
            return Some(false);
        };
        let growth = offset(hp, g.dir);
        let valid = g.can_grow_into(level.block(growth)) && inside_build(level, growth);
        if valid {
            g.grow_head(level, hp, head);
        }
        return Some(valid);
    }
    match name {
        "bamboo_sapling" => {
            let valid = air_at(level, up(pos)) && inside_build(level, up(pos));
            if valid {
                sapling_grow(level, pos);
            }
            Some(valid)
        }
        "bamboo" => Some(bamboo_bonemeal(level, pos)),
        _ => None,
    }
}
