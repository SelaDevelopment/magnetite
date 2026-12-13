// The sculk patch feature and the sculk spreader it drives.

use super::{Feature, Pos, Region};
use crate::feature::behavior;
use crate::feature::block_states::{self, ids};
use crate::feature::pos::{DIRS, Dir, between_closed, p, shuffle};
use crate::feature::provider::jint;
use crate::random::{RandomSource, WorldgenRandom};
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

struct SculkPatch {
    charge_count: i32,
    amount: i32,
    attempts: i32,
    growth_rounds: i32,
    spread_rounds: i32,
}

/// Parses the sculk patch feature.
pub fn parse_sculk(v: &Value) -> Arc<dyn Feature> {
    Arc::new(SculkPatch {
        charge_count: jint(v, "charge_count", 1),
        amount: jint(v, "amount_per_charge", 1),
        attempts: jint(v, "spread_attempts", 1),
        growth_rounds: jint(v, "growth_rounds", 0),
        spread_rounds: jint(v, "spread_rounds", 0),
    })
}

#[derive(Clone)]
struct Cursor {
    pos: Pos,
    charge: i32,
    update_delay: i32,
    decay_delay: i32,
    facings: Option<Vec<Dir>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Behaviour {
    Default,
    Sculk,
    Vein,
}

fn behaviour_of(s: u32) -> Behaviour {
    if ids().sculk.is(s) {
        Behaviour::Sculk
    } else if ids().sculk_vein.is(s) {
        Behaviour::Vein
    } else {
        Behaviour::Default
    }
}

fn has_face(s: u32, d: Dir) -> bool {
    block_states::bool_prop(s, d.name())
}

fn can_attach(r: &Region, pos: Pos, d: Dir) -> bool {
    behavior::multiface_attach(r, pos.rel(d), d)
}

// Spread kinds of the vein spreaders.
const ORDER_ALL: [u8; 3] = [0, 1, 2];
const ORDER_SAME: [u8; 1] = [0];

fn spread_pos(kind: u8, pos: Pos, spread: Dir, from: Dir) -> (Pos, Dir) {
    match kind {
        0 => (pos, spread),
        1 => (pos.rel(spread), from),
        _ => (pos.rel(spread).rel(from), spread.opposite()),
    }
}

fn vein_replaceable(r: &Region, source: Pos, placement: Pos, dir: Dir, existing: u32) -> bool {
    let against = r.get(placement.rel(dir));
    if ids().sculk.is(against)
        || block_states::name(against) == "minecraft:sculk_catalyst"
        || block_states::name(against) == "minecraft:moving_piston"
    {
        return false;
    }
    if source.manhattan(placement) == 2 {
        let n = source.rel(dir.opposite());
        if behavior::is_face_sturdy(r, n, dir) {
            return false;
        }
    }
    if block_states::has_fluid(existing) && !block_states::is_water_fluid(existing) {
        return false;
    }
    if block_states::in_tag("fire", existing) {
        return false;
    }
    magnetite_data::blocks::is_replaceable(existing)
        || block_states::is_air(existing)
        || ids().sculk_vein.is(existing)
        || (ids().water.is(existing) && behavior::fluid_is_source(existing))
}

fn vein_valid_for_placement(r: &Region, old: u32, pos: Pos, dir: Dir) -> bool {
    if !ids().sculk_vein.is(old) || !has_face(old, dir) {
        can_attach(r, pos, dir)
    } else {
        false
    }
}

fn vein_state_for_placement(r: &Region, old: u32, pos: Pos, dir: Dir) -> Option<u32> {
    if !vein_valid_for_placement(r, old, pos, dir) {
        return None;
    }
    let new = if ids().sculk_vein.is(old) {
        old
    } else if block_states::is_water_fluid(old) && behavior::fluid_is_source(old) {
        block_states::with_bool(ids().sculk_vein.def, "waterlogged", true)
    } else {
        ids().sculk_vein.def
    };
    Some(block_states::with_bool(new, dir.name(), true))
}

fn get_spread(
    r: &Region,
    state: u32,
    pos: Pos,
    from: Dir,
    spread: Dir,
    types: &[u8],
) -> Option<(Pos, Dir)> {
    if spread.axis() == from.axis() {
        return None;
    }
    let other_valid = !ids().sculk_vein.is(state);
    if other_valid || (has_face(state, from) && !has_face(state, spread)) {
        for k in types {
            let (sp, sf) = spread_pos(*k, pos, spread, from);
            let existing = r.get(sp);
            if vein_replaceable(r, pos, sp, sf, existing)
                && vein_valid_for_placement(r, existing, sp, sf)
            {
                return Some((sp, sf));
            }
        }
    }
    None
}

fn spread_to_face(r: &mut Region, sp: (Pos, Dir)) -> bool {
    let old = r.get(sp.0);
    match vein_state_for_placement(r, old, sp.0, sf_of(sp)) {
        Some(s) => {
            // World generation spreads veins with post processing like vanilla.
            r.mark(sp.0);
            r.set(sp.0, s)
        }
        None => false,
    }
}

fn sf_of(sp: (Pos, Dir)) -> Dir {
    sp.1
}

fn spread_from_face_toward(
    r: &mut Region,
    state: u32,
    pos: Pos,
    from: Dir,
    spread: Dir,
    types: &[u8],
) -> bool {
    match get_spread(r, state, pos, from, spread, types) {
        Some(sp) => spread_to_face(r, sp),
        None => false,
    }
}

fn spread_all(r: &mut Region, state: u32, pos: Pos, types: &[u8]) -> i64 {
    let mut count = 0;
    for face in DIRS {
        let can_from = !ids().sculk_vein.is(state) || has_face(state, face);
        if !can_from {
            continue;
        }
        for sd in DIRS {
            if spread_from_face_toward(r, state, pos, face, sd, types) {
                count += 1;
            }
        }
    }
    count
}

fn regrow(r: &mut Region, pos: Pos, existing: u32, faces: &[Dir]) -> bool {
    let mut any = false;
    let mut s = ids().sculk_vein.def;
    for f in faces {
        if can_attach(r, pos, *f) {
            s = block_states::with_bool(s, f.name(), true);
            any = true;
        }
    }
    if !any {
        return false;
    }
    if block_states::has_fluid(existing) {
        s = block_states::with_bool(s, "waterlogged", true);
    }
    r.set(pos, s);
    true
}

fn has_any_face(s: u32) -> bool {
    DIRS.iter().any(|d| has_face(s, *d))
}

fn vein_discharge(r: &mut Region, mut state: u32, pos: Pos) {
    if !ids().sculk_vein.is(state) {
        return;
    }
    for d in DIRS {
        if has_face(state, d) && ids().sculk.is(r.get(pos.rel(d))) {
            state = block_states::with_bool(state, d.name(), false);
        }
    }
    if !has_any_face(state) {
        state = if block_states::has_fluid(r.get(pos)) {
            ids().water.def
        } else {
            ids().air.def
        };
    }
    r.set(pos, state);
}

fn on_discharged(r: &mut Region, b: Behaviour, state: u32, pos: Pos) {
    if b == Behaviour::Vein {
        vein_discharge(r, state, pos);
    }
}

fn attempt_spread_vein(
    r: &mut Region,
    b: Behaviour,
    pos: Pos,
    state: u32,
    facings: &Option<Vec<Dir>>,
) -> bool {
    match b {
        Behaviour::Default => match facings {
            None => {
                let here = r.get(pos);
                spread_all(r, here, pos, &ORDER_SAME) > 0
            }
            Some(f) if !f.is_empty() => {
                if !block_states::is_air(state) && !block_states::is_water_fluid(state) {
                    false
                } else {
                    regrow(r, pos, state, f)
                }
            }
            Some(_) => spread_all(r, state, pos, &ORDER_ALL) > 0,
        },
        _ => spread_all(r, state, pos, &ORDER_ALL) > 0,
    }
}

fn can_place_growth(r: &Region, pos: Pos) -> bool {
    let above = r.get(pos.above());
    if !(block_states::is_air(above)
        || (ids().water.is(above) && block_states::is_water_fluid(above)))
    {
        return false;
    }
    let mut count = 0;
    for q in between_closed(pos.off(-4, 0, -4), pos.off(4, 2, 4)) {
        if block_states::in_tag("sculk_growth_inhibitors", r.get(q)) {
            count += 1;
            if count > 2 {
                return false;
            }
        }
    }
    true
}

fn random_growth_state(r: &Region, pos: Pos, rng: &mut Rng) -> u32 {
    let mut s = if rng.next_int_bound(11) == 0 {
        block_states::with_bool(
            block_states::state_of("minecraft:sculk_shrieker", &[]),
            "can_summon",
            true,
        )
    } else {
        block_states::state_of("minecraft:sculk_sensor", &[])
    };
    if block_states::has_prop(s, "waterlogged") && block_states::has_fluid(r.get(pos)) {
        s = block_states::with_bool(s, "waterlogged", true);
    }
    s
}

struct Spreader {
    cursors: Vec<Cursor>,
    replaceable: &'static [bool],
}

const GROWTH_COST: i32 = 50;
const NO_GROWTH_RADIUS: i32 = 1;
const DECAY_RATE: i32 = 5;
const EXTRA_DECAY: i32 = 10;

impl Spreader {
    fn add_cursors(&mut self, pos: Pos, mut charge: i32) {
        while charge > 0 {
            let c = charge.min(1000);
            if self.cursors.len() < 32 {
                self.cursors.push(Cursor {
                    pos,
                    charge: c,
                    update_delay: 0,
                    decay_delay: 1,
                    facings: None,
                });
            }
            charge -= c;
        }
    }

    fn update_cursors(&mut self, r: &mut Region, origin: Pos, rng: &mut Rng, spread_veins: bool) {
        if self.cursors.is_empty() {
            return;
        }
        let mut processed: Vec<Cursor> = Vec::new();
        let mut cursors = std::mem::take(&mut self.cursors);
        for cursor in cursors.iter_mut() {
            let cheb = (cursor.pos.x - origin.x)
                .abs()
                .max((cursor.pos.y - origin.y).abs())
                .max((cursor.pos.z - origin.z).abs());
            if cheb > 1024 {
                continue;
            }
            self.update(cursor, r, origin, rng, spread_veins);
            if cursor.charge > 0 {
                processed.push(cursor.clone());
            }
        }
        self.cursors = processed;
    }

    fn update(
        &self,
        c: &mut Cursor,
        r: &mut Region,
        origin: Pos,
        rng: &mut Rng,
        spread_veins: bool,
    ) {
        if c.charge <= 0 {
            return;
        }
        if c.update_delay > 0 {
            c.update_delay -= 1;
            return;
        }
        let mut state = r.get(c.pos);
        let mut b = behaviour_of(state);
        if spread_veins && attempt_spread_vein(r, b, c.pos, state, &c.facings) {
            if b != Behaviour::Sculk {
                state = r.get(c.pos);
                b = behaviour_of(state);
            }
        }
        c.charge = self.use_charge(b, c, r, origin, rng, spread_veins);
        if c.charge <= 0 {
            on_discharged(r, b, state, c.pos);
            return;
        }
        let transfer = valid_movement_pos(r, c.pos, rng, origin);
        if let Some(t) = transfer {
            on_discharged(r, b, state, c.pos);
            c.pos = t;
            state = r.get(t);
        } else {
            on_discharged(r, b, state, c.pos);
            c.charge = 0;
            return;
        }
        if behaviour_of(state) != Behaviour::Default {
            c.facings = Some(if ids().sculk_vein.is(state) {
                DIRS.iter()
                    .copied()
                    .filter(|d| has_face(state, *d))
                    .collect()
            } else {
                Vec::new()
            });
        }
        c.decay_delay = match b {
            Behaviour::Default => (c.decay_delay - 1).max(0),
            _ => 1,
        };
        c.update_delay = 1;
    }

    fn use_charge(
        &self,
        b: Behaviour,
        c: &Cursor,
        r: &mut Region,
        origin: Pos,
        rng: &mut Rng,
        spread_veins: bool,
    ) -> i32 {
        match b {
            Behaviour::Default => {
                if c.decay_delay > 0 {
                    c.charge
                } else {
                    0
                }
            }
            Behaviour::Sculk => {
                let charge = c.charge;
                if charge != 0 && rng.next_int_bound(DECAY_RATE) == 0 {
                    let cp = c.pos;
                    let d = dist_sqr(cp, origin);
                    let close = d < (NO_GROWTH_RADIUS * NO_GROWTH_RADIUS) as f64;
                    if !close && can_place_growth(r, cp) {
                        if rng.next_int_bound(GROWTH_COST) < charge {
                            let gp = cp.above();
                            let gs = random_growth_state(r, gp, rng);
                            r.set(gp, gs);
                        }
                        (charge - GROWTH_COST).max(0)
                    } else if rng.next_int_bound(EXTRA_DECAY) != 0 {
                        charge
                    } else {
                        charge
                            - if close {
                                1
                            } else {
                                decay_penalty(cp, origin, charge)
                            }
                    }
                } else {
                    charge
                }
            }
            Behaviour::Vein => {
                if spread_veins && self.attempt_place_sculk(r, c.pos, rng) {
                    c.charge - 1
                } else if rng.next_int_bound(DECAY_RATE) == 0 {
                    (c.charge as f32 * 0.5f32).floor() as i32
                } else {
                    c.charge
                }
            }
        }
    }

    fn attempt_place_sculk(&self, r: &mut Region, pos: Pos, rng: &mut Rng) -> bool {
        let state = r.get(pos);
        let mut dirs = DIRS.to_vec();
        shuffle(&mut dirs, rng);
        for support in dirs {
            if has_face(state, support) {
                let sp = pos.rel(support);
                let ss = r.get(sp);
                if self.replaceable[ss as usize] {
                    let sculk = ids().sculk.def;
                    r.set(sp, sculk);
                    spread_all(r, sculk, sp, &ORDER_ALL);
                    let skip = support.opposite();
                    for vd in DIRS {
                        if vd != skip {
                            let vp = sp.rel(vd);
                            let vs = r.get(vp);
                            if ids().sculk_vein.is(vs) {
                                vein_discharge(r, vs, vp);
                            }
                        }
                    }
                    return true;
                }
            }
        }
        false
    }
}

fn dist_sqr(a: Pos, b: Pos) -> f64 {
    let (dx, dy, dz) = ((a.x - b.x) as f64, (a.y - b.y) as f64, (a.z - b.z) as f64);
    dx * dx + dy * dy + dz * dz
}

fn decay_penalty(pos: Pos, origin: Pos, charge: i32) -> i32 {
    let outer = (dist_sqr(pos, origin).sqrt() as f32 - NO_GROWTH_RADIUS as f32).powi(2);
    let max_reach = ((24 - NO_GROWTH_RADIUS) * (24 - NO_GROWTH_RADIUS)) as f32;
    let factor = (outer / max_reach).min(1.0f32);
    1.max((charge as f32 * factor * 0.5f32) as i32)
}

fn neighbour_offsets() -> Vec<Pos> {
    between_closed(p(-1, -1, -1), p(1, 1, 1))
        .into_iter()
        .filter(|q| (q.x == 0 || q.y == 0 || q.z == 0) && !(q.x == 0 && q.y == 0 && q.z == 0))
        .collect()
}

fn unobstructed(r: &Region, from: Pos, d: Dir) -> bool {
    let t = from.rel(d);
    !behavior::is_face_sturdy(r, t, d.opposite())
}

fn movement_unobstructed(r: &Region, from: Pos, to: Pos) -> bool {
    if from.manhattan(to) == 1 {
        return true;
    }
    let (dx, dy, dz) = (to.x - from.x, to.y - from.y, to.z - from.z);
    let dir_x = if dx < 0 { Dir::West } else { Dir::East };
    let dir_y = if dy < 0 { Dir::Down } else { Dir::Up };
    let dir_z = if dz < 0 { Dir::North } else { Dir::South };
    if dx == 0 {
        unobstructed(r, from, dir_y) || unobstructed(r, from, dir_z)
    } else if dy == 0 {
        unobstructed(r, from, dir_x) || unobstructed(r, from, dir_z)
    } else {
        unobstructed(r, from, dir_x) || unobstructed(r, from, dir_y)
    }
}

fn substrate_access(r: &Region, state: u32, pos: Pos) -> bool {
    if !ids().sculk_vein.is(state) {
        return false;
    }
    let tag = block_states::tag("sculk_replaceable");
    DIRS.iter()
        .any(|d| has_face(state, *d) && tag[r.get(pos.rel(*d)) as usize])
}

fn valid_movement_pos(r: &Region, pos: Pos, rng: &mut Rng, origin: Pos) -> Option<Pos> {
    let mut sculk = pos;
    let mut offsets = neighbour_offsets();
    shuffle(&mut offsets, rng);
    for off in offsets {
        let n = pos.off(off.x, off.y, off.z);
        let dsq = (origin.x - n.x) * (origin.x - n.x) + (origin.z - n.z) * (origin.z - n.z);
        if dsq <= 144 {
            let t = r.get(n);
            if behaviour_of(t) != Behaviour::Default && movement_unobstructed(r, pos, n) {
                sculk = n;
                if substrate_access(r, t, n) {
                    break;
                }
            }
        }
    }
    if sculk == pos { None } else { Some(sculk) }
}

impl SculkPatch {
    fn can_spread_from(&self, r: &Region, origin: Pos) -> bool {
        let start = r.get(origin);
        if behaviour_of(start) != Behaviour::Default {
            return true;
        }
        if !block_states::is_air(start)
            && (!ids().water.is(start) || !behavior::fluid_is_source(start))
        {
            return false;
        }
        DIRS.iter()
            .any(|d| behavior::collision_is_full_block(r.get(origin.rel(*d))))
    }
}

impl Feature for SculkPatch {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        if !self.can_spread_from(r, o) {
            return false;
        }
        let mut spreader = Spreader {
            cursors: Vec::new(),
            replaceable: block_states::tag("sculk_replaceable_world_gen"),
        };
        let total = self.spread_rounds + self.growth_rounds;
        for round in 0..total {
            for _ in 0..self.charge_count {
                spreader.add_cursors(o, self.amount);
            }
            let spread_veins = round < self.spread_rounds;
            for _ in 0..self.attempts {
                spreader.update_cursors(r, o, rng, spread_veins);
            }
            spreader.cursors.clear();
        }
        true
    }
}
