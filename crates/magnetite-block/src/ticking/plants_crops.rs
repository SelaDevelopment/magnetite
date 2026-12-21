// Crops, stems, nether wart, sweet berry bush and cocoa.

use super::{
    Sup, air_at, at, dn, double_keeps, full_light, inside_build, may_place_on, sufficient_light, up,
};
use crate::behaviour::{Behaviour, PlaceContext, UseContext, UseResult, behaviour};
use crate::level::{Dir, Level, Pos, flags};
use crate::plugin::kinds::BLOCK_GROW;
use crate::plugin::set_if;
use crate::state::{self, default_state, int, prop, with, with_int};
use crate::ticking::util::{bid, in_tag, set};
use crate::update::set_block;

// Growth speed of a crop block from the farmland around and the crops next to it.
pub(super) fn growth_speed(level: &dyn Level, id: u32, pos: Pos) -> f32 {
    let mut speed = 1.0f32;
    let below = dn(pos);
    for xx in -1..=1 {
        for zz in -1..=1 {
            let mut block_speed = 0.0f32;
            let st = level.block(at(below, xx, 0, zz));
            if in_tag(st, "minecraft:grows_crops") {
                block_speed = 1.0;
                if int(st, "moisture") > 0 {
                    block_speed = 3.0;
                }
            }
            if xx != 0 || zz != 0 {
                block_speed /= 4.0;
            }
            speed += block_speed;
        }
    }
    let same = |p: Pos| bid(level.block(p)) == id;
    let (north, south) = (at(pos, 0, 0, -1), at(pos, 0, 0, 1));
    let (west, east) = (at(pos, -1, 0, 0), at(pos, 1, 0, 0));
    let horizontal = same(west) || same(east);
    let vertical = same(north) || same(south);
    let diagonal = same(at(west, 0, 0, -1))
        || same(at(east, 0, 0, -1))
        || same(at(east, 0, 0, 1))
        || same(at(west, 0, 0, 1));
    if (horizontal && vertical) || diagonal {
        speed /= 2.0;
    }
    speed
}

// Roll for a growth step with the vanilla random call.
fn grows(level: &mut dyn Level, speed: f32) -> bool {
    level.next_int((25.0 / speed) as i32 + 1) == 0
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ck {
    Plain,
    Beetroot,
    Torch,
}

// Wheat, carrots, potatoes, beetroots and torchflower crop.
struct Crop {
    max: i32,
    kind: Ck,
}

impl Crop {
    fn state_for_age(&self, st: u32, age: i32) -> u32 {
        if self.kind == Ck::Torch && age == 2 {
            dflt!("minecraft:torchflower")
        } else {
            with_int(default_state(st), "age", age)
        }
    }

    fn is_max(&self, st: u32) -> bool {
        int(st, "age") >= self.max
    }

    fn step(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if full_light(level, pos) >= 9 {
            let age = int(st, "age");
            if age < self.max {
                let speed = growth_speed(level, bid(st), pos);
                if grows(level, speed) {
                    let next = self.state_for_age(st, age + 1);
                    set_if(level, BLOCK_GROW, pos, next, flags::CLIENTS);
                }
            }
        }
    }
}

impl Behaviour for Crop {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _d: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if self.can_survive(level, st, pos) {
            st
        } else {
            0
        }
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        let b = dn(pos);
        sufficient_light(level, pos)
            && may_place_on(
                Sup::Tag("minecraft:supports_crops"),
                level,
                level.block(b),
                b,
            )
    }

    fn is_randomly_ticking(&self, st: u32) -> bool {
        !self.is_max(st)
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if self.kind != Ck::Plain && level.next_int(3) == 0 {
            return;
        }
        self.step(level, st, pos);
    }
}

// Bone meal growth of a crop.
fn grow_crop(c: &Crop, level: &mut dyn Level, pos: Pos, st: u32) {
    let inc = match c.kind {
        Ck::Torch => 1,
        Ck::Plain => level.next_int(4) + 2,
        Ck::Beetroot => (level.next_int(4) + 2) / 3,
    };
    let age = c.max.min(int(st, "age") + inc);
    set_if(
        level,
        BLOCK_GROW,
        pos,
        c.state_for_age(st, age),
        flags::CLIENTS,
    );
}

static WHEAT: Crop = Crop {
    max: 7,
    kind: Ck::Plain,
};
static BEETROOT: Crop = Crop {
    max: 3,
    kind: Ck::Beetroot,
};
static TORCH_CROP: Crop = Crop {
    max: 2,
    kind: Ck::Torch,
};

fn lower_pitcher(st: u32) -> bool {
    state::is(st, "pitcher_crop") && prop(st, "half") == Some("lower")
}

fn pitcher_double(age: i32) -> bool {
    age >= 3
}

// True when the lower half of a pitcher crop may grow to a new age.
fn pitcher_can_grow(level: &dyn Level, lower: Pos, st: u32, new_age: i32) -> bool {
    let a = up(lower);
    int(st, "age") < 4
        && sufficient_light(level, lower)
        && inside_build(level, a)
        && (!pitcher_double(new_age) || {
            let s = level.block(a);
            state::is_air(s) || state::is(s, "pitcher_crop")
        })
}

fn pitcher_grow(level: &mut dyn Level, lower: Pos, st: u32, inc: i32) {
    let age = (int(st, "age") + inc).min(4);
    if pitcher_can_grow(level, lower, st, age) {
        let new = with_int(st, "age", age);
        // A cancelled grow event leaves both halves alone.
        if !set_if(level, BLOCK_GROW, lower, new, flags::CLIENTS) {
            return;
        }
        if pitcher_double(age) {
            set(level, up(lower), with(new, "half", "upper"));
        }
    }
}

fn pitcher_lower(level: &dyn Level, pos: Pos, st: u32) -> Option<(Pos, u32)> {
    if lower_pitcher(st) {
        return Some((pos, st));
    }
    let b = level.block(dn(pos));
    lower_pitcher(b).then(|| (dn(pos), b))
}

// The pitcher crop.
struct Pitcher;

impl Behaviour for Pitcher {
    fn can_be_replaced(&self, _st: u32, _ctx: &PlaceContext) -> bool {
        false
    }

    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        player: i32,
        creative: bool,
    ) {
        super::lower_goes_quietly(level, st, pos, player, creative);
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
        let survive = self.can_survive(level, st, pos);
        let keeps = !pitcher_double(int(st, "age")) || double_keeps(st, dir, n);
        if keeps && survive { st } else { 0 }
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        if lower_pitcher(st) && !sufficient_light(level, pos) {
            return false;
        }
        let b = dn(pos);
        let below = level.block(b);
        if prop(st, "half") == Some("upper") {
            return bid(below) == bid(st) && prop(below, "half") == Some("lower");
        }
        may_place_on(Sup::Tag("minecraft:supports_crops"), level, below, b)
    }

    fn is_randomly_ticking(&self, st: u32) -> bool {
        prop(st, "half") == Some("lower") && int(st, "age") < 4
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        let speed = growth_speed(level, bid(st), pos);
        if grows(level, speed) {
            pitcher_grow(level, pos, st, 1);
        }
    }
}

static PITCHER: Pitcher = Pitcher;

// Pumpkin and melon stems.
struct Stem {
    stem: Sup,
    fruit: &'static str,
    attached: &'static str,
    fruit_support: &'static str,
}

impl Stem {
    fn tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if full_light(level, pos) < 9 {
            return;
        }
        let speed = growth_speed(level, bid(st), pos);
        if !grows(level, speed) {
            return;
        }
        let age = int(st, "age");
        if age < 7 {
            set_if(
                level,
                BLOCK_GROW,
                pos,
                with_int(st, "age", age + 1),
                flags::CLIENTS,
            );
            return;
        }
        let dir = super::random_horizontal(level);
        let rel = crate::level::offset(pos, dir);
        let below = level.block(dn(rel));
        if air_at(level, rel) && in_tag(below, self.fruit_support) {
            // The fruit is a grow event.
            let fruit = state::default_of(self.fruit);
            let Some(fruit) = crate::plugin::change(BLOCK_GROW, rel, fruit) else {
                return;
            };
            set(level, rel, fruit);
            let attached = with(state::default_of(self.attached), "facing", dir.name());
            set(level, pos, attached);
        }
    }
}

impl Behaviour for Stem {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _d: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if self.can_survive(level, st, pos) {
            st
        } else {
            0
        }
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        let b = dn(pos);
        may_place_on(self.stem, level, level.block(b), b)
    }

    fn is_randomly_ticking(&self, _st: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        self.tick(level, st, pos);
    }
}

static PUMPKIN_STEM: Stem = Stem {
    stem: Sup::Tag("minecraft:supports_pumpkin_stem"),
    fruit: "minecraft:pumpkin",
    attached: "minecraft:attached_pumpkin_stem",
    fruit_support: "minecraft:supports_pumpkin_stem_fruit",
};
static MELON_STEM: Stem = Stem {
    stem: Sup::Tag("minecraft:supports_melon_stem"),
    fruit: "minecraft:melon",
    attached: "minecraft:attached_melon_stem",
    fruit_support: "minecraft:supports_melon_stem_fruit",
};

// Stems that turned towards their fruit.
struct Attached {
    stem: &'static str,
    fruit: &'static str,
    support: Sup,
}

impl Behaviour for Attached {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        n: u32,
    ) -> u32 {
        if !state::is(n, self.fruit) && Some(dir.name()) == prop(st, "facing") {
            return with_int(state::default_of(self.stem), "age", 7);
        }
        if self.can_survive(level, st, pos) {
            st
        } else {
            0
        }
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        let b = dn(pos);
        may_place_on(self.support, level, level.block(b), b)
    }
}

static ATTACHED_PUMPKIN: Attached = Attached {
    stem: "minecraft:pumpkin_stem",
    fruit: "pumpkin",
    support: Sup::Tag("minecraft:supports_pumpkin_stem"),
};
static ATTACHED_MELON: Attached = Attached {
    stem: "minecraft:melon_stem",
    fruit: "melon",
    support: Sup::Tag("minecraft:supports_melon_stem"),
};

// Nether wart.
struct Wart;

impl Behaviour for Wart {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _d: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if self.can_survive(level, st, pos) {
            st
        } else {
            0
        }
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        let b = dn(pos);
        may_place_on(
            Sup::Tag("minecraft:supports_nether_wart"),
            level,
            level.block(b),
            b,
        )
    }

    fn is_randomly_ticking(&self, st: u32) -> bool {
        int(st, "age") < 3
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        let age = int(st, "age");
        if age < 3 && level.next_int(10) == 0 {
            set_if(
                level,
                BLOCK_GROW,
                pos,
                with_int(st, "age", age + 1),
                flags::CLIENTS,
            );
        }
    }
}

static WART: Wart = Wart;

// Sweet berry bush growth.
struct Berry;

impl Behaviour for Berry {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _d: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if self.can_survive(level, st, pos) {
            st
        } else {
            0
        }
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        let b = dn(pos);
        may_place_on(
            Sup::Tag("minecraft:supports_vegetation"),
            level,
            level.block(b),
            b,
        )
    }

    fn is_randomly_ticking(&self, st: u32) -> bool {
        int(st, "age") < 3
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        let age = int(st, "age");
        if age < 3 && level.next_int(5) == 0 && full_light(level, up(pos)) >= 9 {
            let grown = with_int(st, "age", age + 1);
            if !set_if(level, BLOCK_GROW, pos, grown, flags::CLIENTS) {
                return;
            }
            crate::game_event(level, crate::GameEvent::BlockChange, pos, None, Some(grown));
        }
    }

    fn use_item_on(
        &self,
        _level: &mut dyn Level,
        st: u32,
        _pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        let bone = ctx.item.count > 0
            && magnetite_data::registries::ITEM.name(ctx.item.item as u32)
                == Some("minecraft:bone_meal");
        if bone && int(st, "age") != 3 {
            UseResult::Pass
        } else {
            UseResult::TryEmptyHand
        }
    }

    fn use_without_item(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if int(st, "age") <= 1 {
            return UseResult::Pass;
        }
        let picked = with_int(st, "age", 1);
        pick(
            level,
            pos,
            st,
            ("sweet_berry_bush", "sweet_berry_bush"),
            picked,
            (ctx.player, ctx.hand),
        )
    }
}

static BERRY: Berry = Berry;

/// Picks berries off a bush or vine.
pub(super) fn pick(
    level: &mut dyn Level,
    pos: Pos,
    st: u32,
    (table, sound): (&str, &str),
    picked: u32,
    (player, hand): (i32, u8),
) -> UseResult {
    let be = level.block_entity(pos).cloned();
    let params = crate::loot::LootParams {
        interacting: Some(player),
        be: be.as_ref(),
        ..Default::default()
    };
    let path = format!("loot_table/harvest/{table}.json");
    let items = crate::loot::roll_path(level, &path, st, pos, &params);
    let Some(items) = crate::asks::harvest(player, pos, hand, items) else {
        return UseResult::Success;
    };
    for item in items {
        crate::pop_resource(level, pos, item);
    }
    let pitch = 0.8 + level.next_float() * 0.4;
    let at = [
        pos[0] as f64 + 0.5,
        pos[1] as f64 + 0.5,
        pos[2] as f64 + 0.5,
    ];
    level.sound(
        at,
        &format!("minecraft:block.{sound}.pick_berries"),
        1.0,
        pitch,
    );
    set_block(level, pos, picked, flags::CLIENTS);
    crate::game_event(
        level,
        crate::GameEvent::BlockChange,
        pos,
        Some(player),
        Some(picked),
    );
    UseResult::Success
}

// Cocoa pods.
struct Cocoa;

fn facing(st: u32) -> Dir {
    prop(st, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North)
}

impl Behaviour for Cocoa {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        for d in ctx.nearest_looking_directions() {
            if d.is_horizontal() {
                let s = with(default, "facing", d.name());
                if self.can_survive(level, s, ctx.pos) {
                    return Some(s);
                }
            }
        }
        None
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
        if dir == facing(st) && !self.can_survive(level, st, pos) {
            0
        } else {
            st
        }
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        in_tag(
            level.block(crate::level::offset(pos, facing(st))),
            "minecraft:supports_cocoa",
        )
    }

    fn is_randomly_ticking(&self, st: u32) -> bool {
        int(st, "age") < 2
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if level.next_int(5) == 0 {
            let age = int(st, "age");
            if age < 2 {
                set_if(
                    level,
                    BLOCK_GROW,
                    pos,
                    with_int(st, "age", age + 1),
                    flags::CLIENTS,
                );
            }
        }
    }
}

static COCOA: Cocoa = Cocoa;

pub(super) fn lookup(short: &str) -> Option<&'static dyn Behaviour> {
    Some(match short {
        "wheat" | "carrots" | "potatoes" => &WHEAT,
        "beetroots" => &BEETROOT,
        "torchflower_crop" => &TORCH_CROP,
        "pitcher_crop" => &PITCHER,
        "pumpkin_stem" => &PUMPKIN_STEM,
        "melon_stem" => &MELON_STEM,
        "attached_pumpkin_stem" => &ATTACHED_PUMPKIN,
        "attached_melon_stem" => &ATTACHED_MELON,
        "nether_wart" => &WART,
        "sweet_berry_bush" => &BERRY,
        "cocoa" => &COCOA,
        _ => return None,
    })
}

pub(super) fn bonemeal(level: &mut dyn Level, pos: Pos, st: u32) -> Option<bool> {
    let name = super::short(st);
    let crop = match name {
        "wheat" | "carrots" | "potatoes" => Some(&WHEAT),
        "beetroots" => Some(&BEETROOT),
        "torchflower_crop" => Some(&TORCH_CROP),
        _ => None,
    };
    if let Some(c) = crop {
        let valid = !c.is_max(st);
        if valid {
            grow_crop(c, level, pos, st);
        }
        return Some(valid);
    }
    match name {
        "pitcher_crop" => {
            let (lp, ls) = pitcher_lower(level, pos, st).map_or((pos, 0), |x| x);
            let valid = ls != 0 && pitcher_can_grow(level, lp, ls, int(ls, "age") + 1);
            if valid {
                pitcher_grow(level, lp, ls, 1);
            }
            Some(valid)
        }
        "pumpkin_stem" | "melon_stem" => {
            let valid = int(st, "age") != 7;
            if valid {
                let age = 7.min(int(st, "age") + level.next_int(4) + 2);
                let ns = with_int(st, "age", age);
                set_if(level, BLOCK_GROW, pos, ns, flags::CLIENTS);
                if age == 7 {
                    behaviour(ns).random_tick(level, ns, pos);
                }
            }
            Some(valid)
        }
        "sweet_berry_bush" => {
            let age = int(st, "age");
            if age < 3 {
                set_if(
                    level,
                    BLOCK_GROW,
                    pos,
                    with_int(st, "age", age + 1),
                    flags::CLIENTS,
                );
            }
            Some(age < 3)
        }
        "cocoa" => {
            let age = int(st, "age");
            if age < 2 {
                set_if(
                    level,
                    BLOCK_GROW,
                    pos,
                    with_int(st, "age", age + 1),
                    flags::CLIENTS,
                );
            }
            Some(age < 2)
        }
        _ => None,
    }
}
