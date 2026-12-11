// Block behaviour needed while decorating, support shapes and survival rules.

use super::block_states::{self, ids};
use super::pos::{Dir, HORIZONTAL, Pos};
use super::region::Region;
use magnetite_data::blocks;

/// Face support kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// The whole face.
    Full,
    /// The centre of the face.
    Center,
}

// Boxes used for support, leaves and a few blocks override the collision shape.
fn support_boxes(state: u32) -> Vec<[f64; 6]> {
    let i = ids();
    if i.mud.is(state) || i.soul_sand.is(state) {
        return vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
    }
    if block_states::in_tag("leaves", state) {
        return Vec::new();
    }
    if i.snow.is(state) {
        let layers = block_states::int_prop(state, "layers").unwrap_or(1);
        return vec![[0.0, 0.0, 0.0, 1.0, layers as f64 / 8.0, 1.0]];
    }
    blocks::collision_boxes(state).to_vec()
}

// Rectangle of a box seen from a face along an axis, none when the box misses the face plane.
fn face_rects(boxes: &[[f64; 6]], d: Dir) -> Vec<[f64; 4]> {
    let eps = 1.0e-7;
    let (axis, pos) = match d {
        Dir::Up => (1, true),
        Dir::Down => (1, false),
        Dir::South => (2, true),
        Dir::North => (2, false),
        Dir::East => (0, true),
        Dir::West => (0, false),
    };
    let coord = if pos { 1.0 - eps } else { eps };
    let mut out = Vec::new();
    for b in boxes {
        if b[axis] < coord && b[axis + 3] > coord {
            let (u, v) = match axis {
                0 => (1, 2),
                1 => (0, 2),
                _ => (0, 1),
            };
            out.push([b[u], b[v], b[u + 3], b[v + 3]]);
        }
    }
    out
}

fn covers(rects: &[[f64; 4]], target: [f64; 4]) -> bool {
    if rects.is_empty() {
        return false;
    }
    let mut xs = vec![target[0], target[2]];
    let mut zs = vec![target[1], target[3]];
    for r in rects {
        for x in [r[0], r[2]] {
            if x > target[0] && x < target[2] {
                xs.push(x);
            }
        }
        for z in [r[1], r[3]] {
            if z > target[1] && z < target[3] {
                zs.push(z);
            }
        }
    }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    zs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    for xw in xs.windows(2) {
        if xw[1] - xw[0] < 1e-9 {
            continue;
        }
        let cx = (xw[0] + xw[1]) / 2.0;
        for zw in zs.windows(2) {
            if zw[1] - zw[0] < 1e-9 {
                continue;
            }
            let cz = (zw[0] + zw[1]) / 2.0;
            if !rects
                .iter()
                .any(|r| cx > r[0] && cx < r[2] && cz > r[1] && cz < r[3])
            {
                return false;
            }
        }
    }
    true
}

/// True when the state supports on a face.
pub fn state_supports(state: u32, d: Dir, kind: Support) -> bool {
    // Fast path for plain full blocks.
    let boxes = support_boxes(state);
    if boxes.is_empty() {
        return false;
    }
    let rects = face_rects(&boxes, d);
    match kind {
        Support::Full => covers(&rects, [0.0, 0.0, 1.0, 1.0]),
        Support::Center => covers(&rects, [0.4375, 0.4375, 0.5625, 0.5625]),
    }
}

/// True when the face of the block at a position is sturdy.
pub fn is_face_sturdy(r: &Region, p: Pos, d: Dir) -> bool {
    state_supports(r.get(p), d, Support::Full)
}

/// True when the block can support the centre of a face.
pub fn can_support_center(r: &Region, p: Pos, d: Dir) -> bool {
    state_supports(r.get(p), d, Support::Center)
}

/// True for a source fluid of any kind.
pub fn fluid_is_source(state: u32) -> bool {
    if !block_states::has_fluid(state) {
        return false;
    }
    if ids().water.is(state) || ids().lava.is(state) {
        return block_states::int_prop(state, "level") == Some(0);
    }
    true
}

/// True for a full water fluid state.
pub fn water_full(state: u32) -> bool {
    block_states::is_water_fluid(state) && fluid_is_source(state)
}

fn supports(state: u32, tag: &str) -> bool {
    block_states::in_tag(tag, state)
}

fn is_name(state: u32, n: &str) -> bool {
    block_states::name(state) == n
}

fn ends(state: u32, suffix: &str) -> bool {
    block_states::name(state).ends_with(suffix)
}

/// True when the block could stay at the position, like canSurvive.
pub fn can_survive(r: &Region, state: u32, p: Pos) -> bool {
    let n = block_states::name(state);
    let below_pos = p.below();
    let below = r.get(below_pos);
    let veg = || supports(below, "supports_vegetation");
    let i = ids();
    match n {
        "minecraft:short_grass"
        | "minecraft:fern"
        | "minecraft:bush"
        | "minecraft:red_shrub"
        | "minecraft:sweet_berry_bush"
        | "minecraft:firefly_bush"
        | "minecraft:pink_petals"
        | "minecraft:wildflowers"
        | "minecraft:open_eyeblossom"
        | "minecraft:closed_eyeblossom" => veg(),
        "minecraft:dead_bush" | "minecraft:short_dry_grass" | "minecraft:tall_dry_grass" => {
            supports(below, "supports_dry_vegetation")
        }
        "minecraft:brown_mushroom" | "minecraft:red_mushroom" => {
            if supports(below, "overrides_mushroom_light_requirement") {
                true
            } else {
                raw_brightness(r, p) < 13 && blocks::is_solid_render(below)
            }
        }
        "minecraft:azalea" | "minecraft:flowering_azalea" => supports(below, "supports_azalea"),
        "minecraft:crimson_roots" => supports(below, "supports_crimson_roots"),
        "minecraft:warped_roots" => supports(below, "supports_warped_roots"),
        "minecraft:crimson_fungus" => supports(below, "supports_crimson_fungus"),
        "minecraft:warped_fungus" => supports(below, "supports_warped_fungus"),
        "minecraft:nether_sprouts" => supports(below, "supports_nether_sprouts"),
        "minecraft:nether_wart" => supports(below, "supports_nether_wart"),
        "minecraft:cactus" => {
            for d in HORIZONTAL {
                let q = p.rel(d);
                if blocks::is_solid(r.get(q)) || block_states::is_lava_fluid(r.get(q)) {
                    return false;
                }
            }
            let above = r.get(p.above());
            (i.cactus.is(below) || supports(below, "supports_cactus")) && !is_liquid(above)
        }
        "minecraft:sugar_cane" => {
            if i.sugar_cane.is(below) {
                return true;
            }
            if supports(below, "supports_sugar_cane") {
                for d in HORIZONTAL {
                    let q = below_pos.rel(d);
                    let s = r.get(q);
                    if block_states::is_water_fluid(s)
                        || supports(s, "supports_sugar_cane_adjacently")
                    {
                        return true;
                    }
                }
            }
            false
        }
        "minecraft:bamboo" => supports(below, "supports_bamboo"),
        "minecraft:bamboo_sapling" => supports(below, "supports_bamboo"),
        "minecraft:lily_pad" => {
            (block_states::is_water_fluid(below) && fluid_is_source(below)
                || supports(below, "supports_lily_pad"))
                && !block_states::has_fluid(r.get(p))
        }
        "minecraft:seagrass" => {
            (state_supports(below, Dir::Up, Support::Full)
                && !supports(below, "cannot_support_seagrass"))
                && true
        }
        "minecraft:tall_seagrass" => {
            if block_states::prop(state, "half") == Some("upper") {
                let b = below;
                i.tall_seagrass.is(b) && block_states::prop(b, "half") == Some("lower")
            } else {
                let here = r.get(p);
                state_supports(below, Dir::Up, Support::Full)
                    && !supports(below, "cannot_support_seagrass")
                    && water_full(here)
            }
        }
        "minecraft:sea_pickle" => {
            !blocks::collision_boxes(below).is_empty() && face_has_top(below)
                || state_supports(below, Dir::Up, Support::Full)
        }
        "minecraft:kelp" | "minecraft:kelp_plant" => {
            let b = below;
            !supports(b, "cannot_support_kelp")
                && (i.kelp.is(b) || i.kelp_plant.is(b) || state_supports(b, Dir::Up, Support::Full))
        }
        "minecraft:weeping_vines" | "minecraft:weeping_vines_plant" => {
            let a = r.get(p.above());
            block_states::name(a) == "minecraft:weeping_vines"
                || block_states::name(a) == "minecraft:weeping_vines_plant"
                || state_supports(a, Dir::Down, Support::Full)
        }
        "minecraft:twisting_vines" | "minecraft:twisting_vines_plant" => {
            block_states::name(below) == "minecraft:twisting_vines"
                || block_states::name(below) == "minecraft:twisting_vines_plant"
                || state_supports(below, Dir::Up, Support::Full)
        }
        "minecraft:cave_vines" | "minecraft:cave_vines_plant" => {
            let a = r.get(p.above());
            i.cave_vines.is(a)
                || i.cave_vines_plant.is(a)
                || state_supports(a, Dir::Down, Support::Full)
        }
        "minecraft:spore_blossom" => {
            can_support_center(r, p.above(), Dir::Down) && !block_states::is_water_fluid(r.get(p))
        }
        "minecraft:hanging_roots" => state_supports(r.get(p.above()), Dir::Down, Support::Full),
        "minecraft:moss_carpet" => !block_states::is_air(below),
        "minecraft:pale_moss_carpet" => {
            if block_states::bool_prop(state, "bottom") {
                !block_states::is_air(below)
            } else {
                i.pale_moss_carpet.is(below) && block_states::bool_prop(below, "bottom")
            }
        }
        "minecraft:leaf_litter" => state_supports(below, Dir::Up, Support::Full),
        "minecraft:glow_lichen" | "minecraft:sculk_vein" | "minecraft:vine" => {
            multiface_survive(r, state, p)
        }
        "minecraft:big_dripleaf" => {
            i.big_dripleaf.is(below)
                || i.big_dripleaf_stem.is(below)
                || supports(below, "supports_big_dripleaf")
        }
        "minecraft:fire" => state_supports(below, Dir::Up, Support::Full),
        "minecraft:soul_fire" => supports(below, "soul_fire_base_blocks"),
        _ => {
            if ends(state, "_sapling") || is_name(state, "minecraft:mangrove_propagule") {
                if is_name(state, "minecraft:mangrove_propagule")
                    && block_states::bool_prop(state, "hanging")
                {
                    let a = r.get(p.above());
                    return block_states::name(a) == "minecraft:mangrove_leaves"
                        || state_supports(a, Dir::Down, Support::Center);
                }
                return if is_name(state, "minecraft:mangrove_propagule") {
                    supports(below, "supports_mangrove_propagule")
                } else {
                    veg()
                };
            }
            if block_states::has_prop(state, "half") && is_double_plant(n) {
                if block_states::prop(state, "half") == Some("upper") {
                    return block_states::info(below).name == n
                        && block_states::prop(below, "half") == Some("lower");
                }
                return double_lower_support(n, below, r, p);
            }
            if is_flower(n) {
                return veg();
            }
            true
        }
    }
}

fn is_flower(n: &str) -> bool {
    matches!(
        n,
        "minecraft:dandelion"
            | "minecraft:poppy"
            | "minecraft:blue_orchid"
            | "minecraft:allium"
            | "minecraft:azure_bluet"
            | "minecraft:red_tulip"
            | "minecraft:orange_tulip"
            | "minecraft:white_tulip"
            | "minecraft:pink_tulip"
            | "minecraft:oxeye_daisy"
            | "minecraft:cornflower"
            | "minecraft:lily_of_the_valley"
            | "minecraft:torchflower"
            | "minecraft:wither_rose"
            | "minecraft:golden_dandelion"
    )
}

fn is_double_plant(n: &str) -> bool {
    matches!(
        n,
        "minecraft:tall_grass"
            | "minecraft:large_fern"
            | "minecraft:sunflower"
            | "minecraft:lilac"
            | "minecraft:rose_bush"
            | "minecraft:peony"
            | "minecraft:tall_dry_grass"
            | "minecraft:pitcher_plant"
            | "minecraft:small_dripleaf"
    )
}

fn double_lower_support(n: &str, below: u32, r: &Region, p: Pos) -> bool {
    if n == "minecraft:small_dripleaf" {
        return supports(below, "supports_small_dripleaf")
            || (fluid_is_source(r.get(p.above()))
                && block_states::is_water_fluid(r.get(p.above()))
                && supports(below, "supports_vegetation"));
    }
    if n == "minecraft:tall_dry_grass" {
        return supports(below, "supports_dry_vegetation");
    }
    supports(below, "supports_vegetation")
}

fn face_has_top(state: u32) -> bool {
    blocks::collision_boxes(state)
        .iter()
        .any(|b| b[4] >= 1.0 - 1e-7 && b[1] < 1.0)
}

/// True for non air liquid blocks.
pub fn is_liquid(state: u32) -> bool {
    ids().water.is(state) || ids().lava.is(state)
}

// Faces of multiface blocks and vines.
fn multiface_survive(r: &Region, state: u32, p: Pos) -> bool {
    let is_vine = ids().vine.is(state);
    let faces = [
        ("up", Dir::Up),
        ("north", Dir::North),
        ("south", Dir::South),
        ("east", Dir::East),
        ("west", Dir::West),
        ("down", Dir::Down),
    ];
    if is_vine {
        let mut any = false;
        let above = r.get(p.above());
        for (prop, d) in faces {
            if !block_states::bool_prop(state, prop) {
                continue;
            }
            let ok = if d == Dir::Down {
                false
            } else if multiface_attach(r, p.rel(d), d) {
                true
            } else if d == Dir::Up {
                false
            } else {
                ids().vine.is(above) && block_states::bool_prop(above, prop)
            };
            if ok {
                any = true;
            }
        }
        return any;
    }
    let mut any = false;
    for (prop, d) in faces {
        if block_states::bool_prop(state, prop) {
            if !multiface_attach(r, p.rel(d), d) {
                return false;
            }
            any = true;
        }
    }
    any
}

/// True when a neighbour can hold a multiface block facing it.
pub fn multiface_attach(r: &Region, neighbour: Pos, towards: Dir) -> bool {
    let s = r.get(neighbour);
    state_supports(s, towards.opposite(), Support::Full)
        || collision_face_full(s, towards.opposite())
}

/// Raw brightness of an unlit region, the sky layer reads full and the block layer dark.
pub fn raw_brightness(r: &Region, _p: Pos) -> i32 {
    match r.dim {
        crate::generator::Dimension::Nether => 0,
        _ => 15,
    }
}

/// True when the collision shape covers a face fully.
pub fn collision_face_full(state: u32, d: Dir) -> bool {
    let boxes = blocks::collision_boxes(state).to_vec();
    covers(&face_rects(&boxes, d), [0.0, 0.0, 1.0, 1.0])
}

/// Fluid kind and source flag of a state for equality checks.
pub fn fluid_key(state: u32) -> (blocks::Fluid, bool) {
    (block_states::fluid(state), fluid_is_source(state))
}

fn is_vegetation_class(n: &str, state: u32) -> bool {
    matches!(
        n,
        "minecraft:short_grass"
            | "minecraft:fern"
            | "minecraft:bush"
            | "minecraft:red_shrub"
            | "minecraft:sweet_berry_bush"
            | "minecraft:firefly_bush"
            | "minecraft:pink_petals"
            | "minecraft:wildflowers"
            | "minecraft:open_eyeblossom"
            | "minecraft:closed_eyeblossom"
            | "minecraft:dead_bush"
            | "minecraft:short_dry_grass"
            | "minecraft:brown_mushroom"
            | "minecraft:red_mushroom"
            | "minecraft:azalea"
            | "minecraft:flowering_azalea"
            | "minecraft:crimson_roots"
            | "minecraft:warped_roots"
            | "minecraft:crimson_fungus"
            | "minecraft:warped_fungus"
            | "minecraft:nether_sprouts"
            | "minecraft:lily_pad"
            | "minecraft:seagrass"
    ) || n.ends_with("_sapling")
        || is_flower(n)
        || (block_states::has_prop(state, "half") && is_double_plant(n))
}

/// Shape update of a state after a neighbour changed, for the blocks that change by it.
pub fn update_shape(r: &Region, state: u32, pos: Pos, dir: Dir, _npos: Pos, nstate: u32) -> u32 {
    let n = block_states::name(state);
    if block_states::has_prop(state, "snowy")
        && matches!(
            n,
            "minecraft:grass_block" | "minecraft:podzol" | "minecraft:mycelium"
        )
    {
        return if dir == Dir::Up {
            block_states::with_bool(state, "snowy", block_states::in_tag("snow", nstate))
        } else {
            state
        };
    }
    if n == "minecraft:vine" {
        if dir == Dir::Down {
            return state;
        }
        let updated = vine_updated(r, state, pos);
        let any = ["up", "north", "south", "east", "west"]
            .iter()
            .any(|f| block_states::bool_prop(updated, f));
        return if any { updated } else { ids().air.def };
    }
    if block_states::has_prop(state, "half") && is_double_plant(n) {
        let upper = block_states::prop(state, "half") == Some("upper");
        let axis_y = matches!(dir, Dir::Up | Dir::Down);
        let lower_dir_ok = (!upper) != (dir == Dir::Up);
        if !axis_y
            || lower_dir_ok
            || (block_states::name(nstate) == n
                && (block_states::prop(nstate, "half") == Some("upper")) != upper)
        {
            if !upper && dir == Dir::Down && !can_survive(r, state, pos) {
                return ids().air.def;
            }
            return if can_survive(r, state, pos) {
                state
            } else {
                ids().air.def
            };
        }
        return ids().air.def;
    }
    if is_vegetation_class(n, state) && !can_survive(r, state, pos) {
        return ids().air.def;
    }
    state
}

fn vine_updated(r: &Region, mut state: u32, pos: Pos) -> u32 {
    let above_pos = pos.above();
    if block_states::bool_prop(state, "up") {
        state = block_states::with_bool(state, "up", multiface_attach(r, above_pos, Dir::Up));
    }
    let mut above: Option<u32> = None;
    for d in HORIZONTAL {
        let prop = d.name();
        if block_states::bool_prop(state, prop) {
            let mut support = multiface_attach(r, pos.rel(d), d);
            if !support {
                let a = *above.get_or_insert_with(|| r.get(above_pos));
                support = ids().vine.is(a) && block_states::bool_prop(a, prop);
            }
            state = block_states::with_bool(state, prop, support);
        }
    }
    state
}

/// True when the collision shape is a full block.
pub fn collision_is_full_block(state: u32) -> bool {
    blocks::collision_boxes(state).iter().any(|b| {
        b[0] <= 0.0 && b[1] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[4] >= 1.0 && b[5] >= 1.0
    })
}
