// Huge mushrooms and huge fungi.

use super::{Feature, Pos, Region};
use crate::feature::block_states::{self, ids};
use crate::feature::pos::next_int;
use crate::feature::provider::{Pred, StateProvider, jbool, jint, jstr};
use crate::random::{RandomSource, WorldgenRandom};
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

struct Mushroom {
    cap: StateProvider,
    stem: StateProvider,
    radius: i32,
    can_place_on: Pred,
    red: bool,
}

/// Parses a huge mushroom.
pub fn parse_mushroom(v: &Value, red: bool) -> Arc<dyn Feature> {
    Arc::new(Mushroom {
        cap: StateProvider::parse(&v["cap_provider"]),
        stem: StateProvider::parse(&v["stem_provider"]),
        radius: jint(v, "foliage_radius", 2),
        can_place_on: Pred::parse(&v["can_place_on"]),
        red,
    })
}

impl Mushroom {
    fn radius_for_height(&self, tree_height: i32, yo: i32) -> i32 {
        if self.red {
            if (yo < tree_height && yo >= tree_height - 3) || yo == tree_height {
                self.radius
            } else {
                0
            }
        } else if yo <= 3 {
            0
        } else {
            self.radius
        }
    }

    fn place_block(&self, r: &mut Region, pos: Pos, state: u32) {
        let cur = r.get(pos);
        if block_states::is_air(cur) || block_states::in_tag("replaceable_by_mushrooms", cur) {
            r.set(pos, state);
        }
    }

    fn make_cap(&self, r: &mut Region, rng: &mut Rng, o: Pos, tree_height: i32) {
        let fr = self.radius;
        if self.red {
            for dy in tree_height - 3..=tree_height {
                let radius = if dy < tree_height { fr } else { fr - 1 };
                let center = fr - 2;
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        let (min_x, max_x, min_z, max_z) =
                            (dx == -radius, dx == radius, dz == -radius, dz == radius);
                        let x_edge = min_x || max_x;
                        let z_edge = min_z || max_z;
                        if dy >= tree_height || x_edge != z_edge {
                            let pos = o.off(dx, dy, dz);
                            let mut s = self.cap.state(r, rng, o);
                            if block_states::has_prop(s, "west")
                                && block_states::has_prop(s, "east")
                                && block_states::has_prop(s, "north")
                                && block_states::has_prop(s, "south")
                                && block_states::has_prop(s, "up")
                            {
                                s = block_states::with_bool(s, "up", dy >= tree_height - 1);
                                s = block_states::with_bool(s, "west", dx < -center);
                                s = block_states::with_bool(s, "east", dx > center);
                                s = block_states::with_bool(s, "north", dz < -center);
                                s = block_states::with_bool(s, "south", dz > center);
                            }
                            self.place_block(r, pos, s);
                        }
                    }
                }
            }
        } else {
            for dx in -fr..=fr {
                for dz in -fr..=fr {
                    let (min_x, max_x, min_z, max_z) = (dx == -fr, dx == fr, dz == -fr, dz == fr);
                    let x_edge = min_x || max_x;
                    let z_edge = min_z || max_z;
                    if !x_edge || !z_edge {
                        let pos = o.off(dx, tree_height, dz);
                        let west = min_x || (z_edge && dx == 1 - fr);
                        let east = max_x || (z_edge && dx == fr - 1);
                        let north = min_z || (x_edge && dz == 1 - fr);
                        let south = max_z || (x_edge && dz == fr - 1);
                        let mut s = self.cap.state(r, rng, o);
                        if block_states::has_prop(s, "west")
                            && block_states::has_prop(s, "east")
                            && block_states::has_prop(s, "north")
                            && block_states::has_prop(s, "south")
                        {
                            s = block_states::with_bool(s, "west", west);
                            s = block_states::with_bool(s, "east", east);
                            s = block_states::with_bool(s, "north", north);
                            s = block_states::with_bool(s, "south", south);
                        }
                        self.place_block(r, pos, s);
                    }
                }
            }
        }
    }
}

impl Feature for Mushroom {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let mut tree_height = rng.next_int_bound(3) + 4;
        if rng.next_int_bound(12) == 0 {
            tree_height *= 2;
        }
        let y = o.y;
        if !(y >= r.min_y + 1 && y + tree_height + 1 <= r.min_y + r.height - 1) {
            return false;
        }
        if !self.can_place_on.test(r, o.below()) {
            return false;
        }
        for dy in 0..=tree_height {
            let radius = self.radius_for_height(-1, dy);
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let s = r.get(o.off(dx, dy, dz));
                    if !block_states::is_air(s) && !block_states::in_tag("leaves", s) {
                        return false;
                    }
                }
            }
        }
        self.make_cap(r, rng, o, tree_height);
        for dy in 0..tree_height {
            let s = self.stem.state(r, rng, o);
            self.place_block(r, o.above_n(dy), s);
        }
        true
    }
}

struct Fungus {
    base: block_states::StateRange,
    stem: u32,
    hat: u32,
    decor: u32,
    replaceable: Pred,
    planted: bool,
}

/// Parses a huge fungus.
pub fn parse_fungus(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Fungus {
        base: block_states::block(jstr(v, "valid_base_block")),
        stem: block_states::state_from_json(&v["stem_state"]),
        hat: block_states::state_from_json(&v["hat_state"]),
        decor: block_states::state_from_json(&v["decor_state"]),
        replaceable: Pred::parse(&v["replaceable_blocks"]),
        planted: jbool(v, "planted", false),
    })
}

impl Fungus {
    fn replaceable_at(&self, r: &Region, pos: Pos, check_plants: bool) -> bool {
        if magnetite_data::blocks::is_replaceable(r.get(pos)) {
            true
        } else if check_plants {
            self.replaceable.test(r, pos)
        } else {
            false
        }
    }

    fn place_stem(&self, r: &mut Region, rng: &mut Rng, o: Pos, total: i32, huge: bool) {
        let sr: i32 = if huge { 1 } else { 0 };
        for dx in -sr..=sr {
            for dz in -sr..=sr {
                let corner = huge && dx.abs() == sr && dz.abs() == sr;
                for dy in 0..total {
                    let pos = o.off(dx, dy, dz);
                    if self.replaceable_at(r, pos, true) {
                        if self.planted {
                            if !block_states::is_air(r.get(pos.below())) {
                                r.set(pos, ids().air.def);
                            }
                            r.set(pos, self.stem);
                        } else if corner {
                            if rng.next_float() < 0.1f32 {
                                r.set(pos, self.stem);
                            }
                        } else {
                            r.set(pos, self.stem);
                        }
                    }
                }
            }
        }
    }

    fn hat_block(
        &self,
        r: &mut Region,
        rng: &mut Rng,
        pos: Pos,
        decor_p: f32,
        hat_p: f32,
        vines_p: f32,
    ) {
        if rng.next_float() < decor_p {
            r.set(pos, self.decor);
        } else if rng.next_float() < hat_p {
            r.set(pos, self.hat);
            if rng.next_float() < vines_p {
                weeping_vines(r, rng, pos);
            }
        }
    }

    fn hat_drop(&self, r: &mut Region, rng: &mut Rng, pos: Pos, vines: bool) {
        if block_states::info(r.get(pos.below())).name == block_states::info(self.hat).name {
            r.set(pos, self.hat);
        } else if (rng.next_float() as f64) < 0.15 {
            r.set(pos, self.hat);
            if vines && rng.next_int_bound(11) == 0 {
                weeping_vines(r, rng, pos);
            }
        }
    }

    fn place_hat(&self, r: &mut Region, rng: &mut Rng, o: Pos, total: i32, huge: bool) {
        let vines = ids().nether_wart_block.is(self.hat);
        let hat_height = (rng.next_int_bound(1 + total / 3) + 5).min(total);
        let hat_start = total - hat_height;
        for dy in hat_start..=total {
            let mut radius = if dy < total - rng.next_int_bound(3) {
                2
            } else {
                1
            };
            if hat_height > 8 && dy < hat_start + 4 {
                radius = 3;
            }
            if huge {
                radius += 1;
            }
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let edge_x = dx == -radius || dx == radius;
                    let edge_z = dz == -radius || dz == radius;
                    let inside = !edge_x && !edge_z && dy != total;
                    let corner = edge_x && edge_z;
                    let bottom = dy < hat_start + 3;
                    let pos = o.off(dx, dy, dz);
                    if self.replaceable_at(r, pos, false) {
                        if self.planted && !block_states::is_air(r.get(pos.below())) {
                            r.set(pos, ids().air.def);
                        }
                        if bottom {
                            if !inside {
                                self.hat_drop(r, rng, pos, vines);
                            }
                        } else if inside {
                            self.hat_block(r, rng, pos, 0.1, 0.2, if vines { 0.1 } else { 0.0 });
                        } else if corner {
                            self.hat_block(r, rng, pos, 0.01, 0.7, if vines { 0.083 } else { 0.0 });
                        } else {
                            self.hat_block(
                                r,
                                rng,
                                pos,
                                5.0e-4,
                                0.98,
                                if vines { 0.07 } else { 0.0 },
                            );
                        }
                    }
                }
            }
        }
    }
}

fn weeping_vines(r: &mut Region, rng: &mut Rng, hat_pos: Pos) {
    let place = hat_pos.below();
    if r.is_air(place) {
        let mut goal = next_int(rng, 1, 5);
        if rng.next_int_bound(7) == 0 {
            goal *= 2;
        }
        let mut pos = place;
        for height in 0..=goal {
            if r.is_air(pos) {
                if height == goal || !r.is_air(pos.below()) {
                    let age = next_int(rng, 23, 25);
                    r.set(
                        pos,
                        block_states::with_int(ids().weeping_vines.def, "age", age),
                    );
                    break;
                }
                r.set(
                    pos,
                    block_states::default_of("minecraft:weeping_vines_plant"),
                );
            }
            pos = pos.below();
        }
    }
}

impl Feature for Fungus {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        if !self.base.is(r.get(o.below())) {
            return false;
        }
        let mut total = next_int(rng, 4, 13);
        if rng.next_int_bound(12) == 0 {
            total *= 2;
        }
        if !self.planted && o.y + total + 1 >= r.gen_depth {
            return false;
        }
        let huge = !self.planted && rng.next_float() < 0.06f32;
        r.set(o, ids().air.def);
        self.place_stem(r, rng, o, total, huge);
        self.place_hat(r, rng, o, total, huge);
        true
    }
}
