// Saplings with their tree growers, azalea, mushrooms, huge mushroom blocks and fungus.

use super::{
    Sup, air_at, at, dn, inside_build, may_place_on, short, up, water_source_at, water_tick,
};
use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, Level, Pos, flags};
use crate::state::{self, int, with_flag, with_int};
use crate::ticking::fluid::fluid_at;
use crate::ticking::util::{bid, in_tag};
use crate::update::set_block;

type Weighted = &'static [(&'static str, i32)];

// A tree grower with its weighted feature lists and the height of its shortest tree.
struct Grower {
    trees: Weighted,
    mega: Weighted,
    flower: Weighted,
    min_height: i32,
}

static OAK: Grower = Grower {
    trees: &[("minecraft:oak", 9), ("minecraft:fancy_oak", 1)],
    mega: &[],
    flower: &[
        ("minecraft:oak_bees_005", 9),
        ("minecraft:fancy_oak_bees_005", 1),
    ],
    min_height: 4,
};
static SPRUCE: Grower = Grower {
    trees: &[("minecraft:spruce", 1)],
    mega: &[("minecraft:mega_spruce", 1), ("minecraft:mega_pine", 1)],
    flower: &[],
    min_height: 5,
};
static MANGROVE: Grower = Grower {
    trees: &[("minecraft:mangrove", 15), ("minecraft:tall_mangrove", 85)],
    mega: &[],
    flower: &[],
    min_height: 2,
};
static AZALEA: Grower = Grower {
    trees: &[("minecraft:azalea_tree", 1)],
    mega: &[],
    flower: &[],
    min_height: 4,
};
static BIRCH: Grower = Grower {
    trees: &[("minecraft:birch", 1)],
    mega: &[],
    flower: &[("minecraft:birch_bees_005", 1)],
    min_height: 5,
};
static JUNGLE: Grower = Grower {
    trees: &[("minecraft:jungle_tree_no_vine", 1)],
    mega: &[("minecraft:mega_jungle_tree", 1)],
    flower: &[],
    min_height: 4,
};
static ACACIA: Grower = Grower {
    trees: &[("minecraft:acacia", 1)],
    mega: &[],
    flower: &[],
    min_height: 5,
};
static CHERRY: Grower = Grower {
    trees: &[("minecraft:cherry", 1)],
    mega: &[],
    flower: &[("minecraft:cherry_bees_005", 1)],
    min_height: 7,
};
static DARK_OAK: Grower = Grower {
    trees: &[],
    mega: &[("minecraft:dark_oak", 1)],
    flower: &[],
    min_height: 0,
};
static PALE_OAK: Grower = Grower {
    trees: &[],
    mega: &[("minecraft:pale_oak_bonemeal", 1)],
    flower: &[],
    min_height: 0,
};
static POPLAR: Grower = Grower {
    trees: &[
        ("minecraft:red_poplar", 1),
        ("minecraft:orange_poplar", 1),
        ("minecraft:yellow_poplar", 1),
    ],
    mega: &[],
    flower: &[],
    min_height: 7,
};

// Picks from a weighted list with one random call, none when the list is empty.
fn pick(level: &mut dyn Level, list: Weighted) -> Option<&'static str> {
    if list.is_empty() {
        return None;
    }
    let total: i32 = list.iter().map(|e| e.1).sum();
    let mut r = level.next_int(total);
    for (name, w) in list {
        if r < *w {
            return Some(name);
        }
        r -= w;
    }
    None
}

fn has_flowers(level: &dyn Level, pos: Pos) -> bool {
    (-2..=2).any(|dx| {
        (-1..=1).any(|dy| {
            (-2..=2).any(|dz| in_tag(level.block(at(pos, dx, dy, dz)), "minecraft:flowers"))
        })
    })
}

// Finds the corner offset of a two by two group of saplings that includes the position.
fn find_two_by_two(level: &dyn Level, st: u32, pos: Pos) -> Option<(i32, i32)> {
    for dx in [0, -1] {
        for dz in [0, -1] {
            let all = [(0, 0), (1, 0), (0, 1), (1, 1)]
                .iter()
                .all(|(a, b)| bid(level.block(at(pos, dx + a, 0, dz + b))) == bid(st));
            if all {
                return Some((dx, dz));
            }
        }
    }
    None
}

impl Grower {
    fn feature(&self, level: &mut dyn Level, flowers: bool) -> Option<&'static str> {
        if flowers && !self.flower.is_empty() {
            pick(level, self.flower)
        } else {
            pick(level, self.trees)
        }
    }

    fn can_grow(&self, level: &mut dyn Level, pos: Pos, st: u32) -> bool {
        let flowers = has_flowers(level, pos);
        let feature = self.feature(level, flowers);
        let mega = pick(level, self.mega);
        if feature.is_none() && mega.is_some() {
            find_two_by_two(level, st, pos).is_some()
        } else {
            true
        }
    }

    fn grow_tree(&self, level: &mut dyn Level, pos: Pos, st: u32) -> bool {
        if let Some(mega) = pick(level, self.mega)
            && let Some((dx, dz)) = find_two_by_two(level, st, pos)
        {
            return level.place_feature(mega, at(pos, dx, 0, dz));
        }
        let flowers = has_flowers(level, pos);
        match self.feature(level, flowers) {
            Some(f) => level.place_feature(f, pos),
            None => false,
        }
    }
}

// Saplings and the mangrove propagule.
struct Sapling {
    grower: &'static Grower,
    propagule: bool,
}

impl Sapling {
    fn advance(&self, level: &mut dyn Level, pos: Pos, st: u32) {
        if int(st, "stage") == 0 {
            let fl = flags::SKIP_BLOCK_ENTITY_SIDEEFFECTS | flags::INVISIBLE;
            set_block(level, pos, with_int(st, "stage", 1), fl);
        } else {
            self.grower.grow_tree(level, pos, st);
        }
    }
}

fn hanging(st: u32) -> bool {
    state::flag(st, "hanging")
}

impl Behaviour for Sapling {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        if !self.propagule {
            return Some(default);
        }
        let s = with_flag(default, "waterlogged", water_source_at(level, ctx.pos));
        Some(with_int(s, "age", 4))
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
        if self.propagule {
            if state::flag(st, "waterlogged") {
                water_tick(level, pos);
            }
            if dir == Dir::Up && !self.can_survive(level, st, pos) {
                return 0;
            }
        }
        if self.can_survive(level, st, pos) {
            st
        } else {
            0
        }
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        if self.propagule && hanging(st) {
            return in_tag(
                level.block(up(pos)),
                "minecraft:supports_hanging_mangrove_propagule",
            );
        }
        let b = dn(pos);
        let sup = if self.propagule {
            "minecraft:supports_mangrove_propagule"
        } else {
            "minecraft:supports_vegetation"
        };
        may_place_on(Sup::Tag(sup), level, level.block(b), b)
    }

    fn is_randomly_ticking(&self, _st: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if !self.propagule {
            if level.raw_brightness(up(pos)) >= 9 && level.next_int(7) == 0 {
                self.advance(level, pos, st);
            }
        } else if !hanging(st) {
            if level.next_int(7) == 0 {
                self.advance(level, pos, st);
            }
        } else if int(st, "age") != 4 {
            set_block(
                level,
                pos,
                with_int(st, "age", int(st, "age") + 1),
                flags::CLIENTS,
            );
        }
    }
}

macro_rules! sapling {
    ($n:ident, $g:expr, $p:expr) => {
        static $n: Sapling = Sapling {
            grower: &$g,
            propagule: $p,
        };
    };
}
sapling!(S_OAK, OAK, false);
sapling!(S_SPRUCE, SPRUCE, false);
sapling!(S_BIRCH, BIRCH, false);
sapling!(S_JUNGLE, JUNGLE, false);
sapling!(S_ACACIA, ACACIA, false);
sapling!(S_CHERRY, CHERRY, false);
sapling!(S_DARK_OAK, DARK_OAK, false);
sapling!(S_PALE_OAK, PALE_OAK, false);
sapling!(S_POPLAR, POPLAR, false);
sapling!(S_PROPAGULE, MANGROVE, true);

fn grower_of(name: &str) -> Option<&'static Sapling> {
    Some(match name {
        "oak_sapling" => &S_OAK,
        "spruce_sapling" => &S_SPRUCE,
        "birch_sapling" => &S_BIRCH,
        "jungle_sapling" => &S_JUNGLE,
        "acacia_sapling" => &S_ACACIA,
        "cherry_sapling" => &S_CHERRY,
        "dark_oak_sapling" => &S_DARK_OAK,
        "pale_oak_sapling" => &S_PALE_OAK,
        "poplar_sapling" => &S_POPLAR,
        "mangrove_propagule" => &S_PROPAGULE,
        _ => return None,
    })
}

// Flowering and plain azalea bushes.
struct Azalea;

impl Behaviour for Azalea {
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
            Sup::Tag("minecraft:supports_azalea"),
            level,
            level.block(b),
            b,
        )
    }
}

static AZALEA_BLOCK: Azalea = Azalea;

// The small mushrooms.
struct Mushroom {
    feature: &'static str,
    // Cap radius of the huge mushroom feature, which sets the room bone meal needs.
    foliage_radius: i32,
}

// The top of the block below carries a thin block at its center.
fn supported(level: &dyn Level, pos: Pos) -> bool {
    crate::blocks::util::can_support_center(level, dn(pos), Dir::Up)
}

// A mushroom spreads only into air in the dark, or onto blocks that ignore the light.
fn can_spread_to(level: &dyn Level, pos: Pos) -> bool {
    air_at(level, pos)
        && (in_tag(
            level.block(dn(pos)),
            "minecraft:overrides_mushroom_light_requirement",
        ) || level.raw_brightness(pos) < 13 && supported(level, pos))
}

// True when at most four of the same mushroom grow around a position.
fn can_spread(level: &dyn Level, pos: Pos, st: u32) -> bool {
    let mut n = 0;
    for dx in -4..=4 {
        for dy in -1..=1 {
            for dz in -4..=4 {
                if bid(level.block(at(pos, dx, dy, dz))) == bid(st) {
                    n += 1;
                    if n > 4 {
                        return false;
                    }
                }
            }
        }
    }
    true
}

fn random_offset(level: &mut dyn Level, pos: Pos) -> Pos {
    let dx = level.next_int(3) - 1;
    let dy = level.next_int(2) - level.next_int(2);
    let dz = level.next_int(3) - 1;
    at(pos, dx, dy, dz)
}

impl Behaviour for Mushroom {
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
        supported(level, pos)
    }

    fn is_randomly_ticking(&self, _st: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if level.next_int(25) != 0 || !can_spread(level, pos, st) {
            return;
        }
        let source = pos;
        let mut pos = pos;
        let mut offset = random_offset(level, pos);
        for _ in 0..4 {
            if can_spread_to(level, offset) {
                pos = offset;
            }
            offset = random_offset(level, pos);
        }
        if can_spread_to(level, offset) {
            crate::plugin::spread_if(level, offset, source, st, flags::CLIENTS);
        }
    }
}

static BROWN_MUSHROOM: Mushroom = Mushroom {
    feature: "minecraft:huge_brown_mushroom",
    foliage_radius: 3,
};
static RED_MUSHROOM: Mushroom = Mushroom {
    feature: "minecraft:huge_red_mushroom",
    foliage_radius: 2,
};

// Huge mushroom blocks hide the faces that touch each other.
struct HugeMushroom;

impl Behaviour for HugeMushroom {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let mut s = default;
        for d in Dir::ALL {
            let n = level.block(crate::level::offset(ctx.pos, d));
            s = with_flag(s, d.name(), bid(n) != bid(default));
        }
        Some(s)
    }

    fn update_shape(
        &self,
        _l: &mut dyn Level,
        st: u32,
        _p: Pos,
        dir: Dir,
        _np: Pos,
        n: u32,
    ) -> u32 {
        if bid(n) == bid(st) {
            with_flag(st, dir.name(), false)
        } else {
            st
        }
    }
}

static HUGE: HugeMushroom = HugeMushroom;

// Crimson and warped fungus.
struct Fungus {
    support: Sup,
    required: &'static str,
    feature: &'static str,
}

impl Behaviour for Fungus {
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
        may_place_on(self.support, level, level.block(b), b)
    }
}

static CRIMSON_FUNGUS: Fungus = Fungus {
    support: Sup::Tag("minecraft:supports_crimson_fungus"),
    required: "crimson_nylium",
    feature: "minecraft:crimson_fungus_planted",
};
static WARPED_FUNGUS: Fungus = Fungus {
    support: Sup::Tag("minecraft:supports_warped_fungus"),
    required: "warped_nylium",
    feature: "minecraft:warped_fungus_planted",
};

pub(super) fn lookup(short: &str) -> Option<&'static dyn Behaviour> {
    if let Some(s) = grower_of(short) {
        return Some(s);
    }
    Some(match short {
        "azalea" | "flowering_azalea" => &AZALEA_BLOCK,
        "brown_mushroom" => &BROWN_MUSHROOM,
        "red_mushroom" => &RED_MUSHROOM,
        "brown_mushroom_block" | "red_mushroom_block" | "mushroom_stem" => &HUGE,
        "crimson_fungus" => &CRIMSON_FUNGUS,
        "warped_fungus" => &WARPED_FUNGUS,
        _ => return None,
    })
}

pub(super) fn bonemeal(level: &mut dyn Level, pos: Pos, st: u32) -> Option<bool> {
    let name = short(st);
    if let Some(s) = grower_of(name) {
        if s.propagule {
            let grown = int(st, "age") == 4;
            if hanging(st) {
                if grown {
                    return Some(false);
                }
                set_block(
                    level,
                    pos,
                    with_int(st, "age", int(st, "age") + 1),
                    flags::CLIENTS,
                );
                return Some(true);
            }
            if level.next_float() < 0.45 {
                s.advance(level, pos, st);
            }
            return Some(true);
        }
        let valid = s.grower.can_grow(level, pos, st)
            && inside_build(level, at(pos, 0, s.grower.min_height, 0));
        if valid && level.next_float() < 0.45 {
            s.advance(level, pos, st);
        }
        return Some(valid);
    }
    match name {
        "azalea" | "flowering_azalea" => {
            let valid = inside_build(level, at(pos, 0, AZALEA.min_height + 2, 0))
                && fluid_at(level, up(pos)).is_none();
            if valid && level.next_float() < 0.45 {
                AZALEA.grow_tree(level, pos, st);
            }
            Some(valid)
        }
        "brown_mushroom" | "red_mushroom" => {
            let m = if name == "red_mushroom" {
                &RED_MUSHROOM
            } else {
                &BROWN_MUSHROOM
            };
            let valid = inside_build(level, at(pos, 0, 4 + m.foliage_radius, 0));
            if valid && level.next_float() < 0.4 {
                level.place_feature(m.feature, pos);
            }
            Some(valid)
        }
        "crimson_fungus" | "warped_fungus" => {
            let f = if name == "warped_fungus" {
                &WARPED_FUNGUS
            } else {
                &CRIMSON_FUNGUS
            };
            let below = level.block(dn(pos));
            let valid = state::is(below, f.required) && inside_build(level, up(pos));
            if valid && level.next_float() < 0.4 {
                level.place_feature(f.feature, pos);
            }
            Some(valid)
        }
        _ => None,
    }
}
