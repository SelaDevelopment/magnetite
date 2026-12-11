// Icebergs, blue ice and ice spikes.

use super::{Feature, Pos, Region};
use crate::feature::block_states::{self, ids};
use crate::feature::pos::{DIRS, Dir, p};
use crate::feature::provider::Pred;
use crate::random::{RandomSource, WorldgenRandom};
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

struct Iceberg {
    state: u32,
}

/// Parses the iceberg feature.
pub fn parse_iceberg(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Iceberg {
        state: block_states::state_from_json(&v["state"]),
    })
}

fn is_iceberg_state(s: u32) -> bool {
    ids().packed_ice.is(s) || ids().snow_block.is(s) || ids().blue_ice.is(s)
}

fn ceil_f(v: f32) -> i32 {
    v.ceil() as i32
}

fn sq(v: i32) -> f32 {
    (v as f64 * v as f64) as f32
}

impl Iceberg {
    fn signed_circle(&self, xo: i32, zo: i32, origin: Pos, radius: i32, rng: &mut Rng) -> f64 {
        let off = 10.0f32 * rng.next_float().clamp(0.2f32, 0.8f32) / radius as f32;
        let dx = (xo - origin.x) as f64;
        let dz = (zo - origin.z) as f64;
        off as f64 + dx * dx + dz * dz - (radius as f64) * (radius as f64)
    }

    fn signed_ellipse(&self, xo: i32, zo: i32, origin: Pos, a: i32, c: i32, angle: f64) -> f64 {
        let x = (xo - origin.x) as f64;
        let z = (zo - origin.z) as f64;
        let t1 = (x * angle.cos() - z * angle.sin()) / a as f64;
        let t2 = (x * angle.sin() + z * angle.cos()) / c as f64;
        t1 * t1 + t2 * t2 - 1.0
    }

    fn radius_round(&self, rng: &mut Rng, y_off: i32, height: i32, width: i32) -> i32 {
        let k = 3.5f32 - rng.next_float();
        let mut scale = (1.0f32 - sq(y_off) / (height as f32 * k)) * width as f32;
        if height > 15 + rng.next_int_bound(5) {
            let temp = if y_off < 3 + rng.next_int_bound(6) {
                y_off / 2
            } else {
                y_off
            };
            scale = (1.0f32 - temp as f32 / (height as f32 * k * 0.4f32)) * width as f32;
        }
        ceil_f(scale / 2.0f32)
    }

    fn radius_ellipse(&self, y_off: i32, height: i32, width: i32) -> i32 {
        let scale = (1.0f32 - sq(y_off) / (height as f32 * 1.0f32)) * width as f32;
        ceil_f(scale / 2.0f32)
    }

    fn radius_steep(&self, rng: &mut Rng, y_off: i32, height: i32, width: i32) -> i32 {
        let k = 1.0f32 + rng.next_float() / 2.0f32;
        let scale = (1.0f32 - y_off as f32 / (height as f32 * k)) * width as f32;
        ceil_f(scale / 2.0f32)
    }

    #[allow(clippy::too_many_arguments)]
    fn set_block(
        &self,
        r: &mut Region,
        rng: &mut Rng,
        pos: Pos,
        h_diff: i32,
        height: i32,
        ellipse: bool,
        snow_top: bool,
    ) {
        let s = r.get(pos);
        if block_states::is_air(s) || ids().snow_block.is(s) || ids().ice.is(s) || ids().water.is(s)
        {
            let randomness = !ellipse || rng.next_double() > 0.05;
            let divisor = if ellipse { 3 } else { 2 };
            if snow_top
                && !ids().water.is(s)
                && (h_diff as f64)
                    <= rng.next_int_bound(1.max(height / divisor)) as f64 + height as f64 * 0.6
                && randomness
            {
                r.set(pos, ids().snow_block.def);
            } else {
                r.set(pos, self.state);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn gen_block(
        &self,
        r: &mut Region,
        rng: &mut Rng,
        origin: Pos,
        height: i32,
        xo: i32,
        y_off: i32,
        zo: i32,
        radius: i32,
        a: i32,
        ellipse: bool,
        c_shape: i32,
        angle: f64,
        snow_top: bool,
    ) {
        let signed = if ellipse {
            let mut c = c_shape;
            if y_off > 0 && height - y_off <= 3 {
                c -= 4 - (height - y_off);
            }
            self.signed_ellipse(xo, zo, Pos::default(), a, c, angle)
        } else {
            self.signed_circle(xo, zo, Pos::default(), radius, rng)
        };
        if signed < 0.0 {
            let pos = origin.off(xo, y_off, zo);
            let compare = if ellipse {
                -0.5
            } else {
                (-6 - rng.next_int_bound(3)) as f64
            };
            if signed > compare && rng.next_double() > 0.9 {
                return;
            }
            self.set_block(r, rng, pos, height - y_off, height, ellipse, snow_top);
        }
    }

    fn smooth(
        &self,
        r: &mut Region,
        origin: Pos,
        width: i32,
        height: i32,
        ellipse: bool,
        ellipse_a: i32,
    ) {
        let a = if ellipse { ellipse_a } else { width / 2 };
        let air = ids().air.def;
        for x in -a..=a {
            for z in -a..=a {
                for y_off in 0..=height {
                    let pos = origin.off(x, y_off, z);
                    let s = r.get(pos);
                    if is_iceberg_state(s) || ids().snow.is(s) {
                        if block_states::is_air(r.get(pos.below())) {
                            r.set(pos, air);
                            r.set(pos.above(), air);
                        } else if is_iceberg_state(s) {
                            let sides = [
                                pos.rel(Dir::West),
                                pos.rel(Dir::East),
                                pos.rel(Dir::North),
                                pos.rel(Dir::South),
                            ];
                            let counter = sides
                                .iter()
                                .filter(|q| !is_iceberg_state(r.get(**q)))
                                .count();
                            if counter >= 3 {
                                r.set(pos, air);
                            }
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn carve(
        &self,
        r: &mut Region,
        radius: i32,
        y_off: i32,
        global: Pos,
        under: bool,
        angle: f64,
        local: Pos,
        ellipse_a: i32,
        ellipse_c: i32,
    ) {
        let a = radius + 1 + ellipse_a / 3;
        let c = (radius - 3).min(3) + ellipse_c / 2 - 1;
        for xo in -a..a {
            for zo in -a..a {
                let d = self.signed_ellipse(xo, zo, local, a, c, angle);
                if d < 0.0 {
                    let pos = global.off(xo, y_off, zo);
                    let s = r.get(pos);
                    if is_iceberg_state(s) || ids().snow_block.is(s) {
                        if under {
                            r.set(pos, ids().water.def);
                        } else {
                            r.set(pos, ids().air.def);
                            if ids().snow.is(r.get(pos.above())) {
                                r.set(pos.above(), ids().air.def);
                            }
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn cut_out(
        &self,
        rng: &mut Rng,
        r: &mut Region,
        width: i32,
        height: i32,
        global: Pos,
        ellipse: bool,
        ellipse_a: i32,
        shape_angle: f64,
        ellipse_c: i32,
    ) {
        let sign_x = if rng.next_bool() { -1 } else { 1 };
        let sign_z = if rng.next_bool() { -1 } else { 1 };
        let mut x_off = rng.next_int_bound((width / 2 - 2).max(1));
        if rng.next_bool() {
            x_off = width / 2 + 1 - rng.next_int_bound((width - width / 2 - 1).max(1));
        }
        let mut z_off = rng.next_int_bound((width / 2 - 2).max(1));
        if rng.next_bool() {
            z_off = width / 2 + 1 - rng.next_int_bound((width - width / 2 - 1).max(1));
        }
        if ellipse {
            let v = rng.next_int_bound((ellipse_a - 5).max(1));
            x_off = v;
            z_off = v;
        }
        let local = p(sign_x * x_off, 0, sign_z * z_off);
        let angle = if ellipse {
            shape_angle + 1.5707963267948966
        } else {
            rng.next_double() * 2.0 * std::f64::consts::PI
        };
        for y_off in 0..height - 3 {
            let radius = self.radius_round(rng, y_off, height, width);
            self.carve(
                r, radius, y_off, global, false, angle, local, ellipse_a, ellipse_c,
            );
        }
        let mut y_off = -1;
        while y_off > -height + rng.next_int_bound(5) {
            let radius = self.radius_steep(rng, -y_off, height, width);
            self.carve(
                r, radius, y_off, global, true, angle, local, ellipse_a, ellipse_c,
            );
            y_off -= 1;
        }
    }
}

impl Feature for Iceberg {
    fn place(&self, r: &mut Region, rng: &mut Rng, origin: Pos) -> bool {
        let origin = p(origin.x, r.sea_level, origin.z);
        let snow_top = rng.next_double() > 0.7;
        let shape_angle = rng.next_double() * 2.0 * std::f64::consts::PI;
        let ellipse_a = 11 - rng.next_int_bound(5);
        let ellipse_c = 3 + rng.next_int_bound(3);
        let ellipse = rng.next_double() > 0.7;
        let mut over = if ellipse {
            rng.next_int_bound(6) + 6
        } else {
            rng.next_int_bound(15) + 3
        };
        if !ellipse && rng.next_double() > 0.9 {
            over += rng.next_int_bound(19) + 7;
        }
        let under = (over + rng.next_int_bound(11)).min(18);
        let width = (over + rng.next_int_bound(7) - rng.next_int_bound(5)).min(11);
        let a = if ellipse { ellipse_a } else { 11 };
        for xo in -a..a {
            for zo in -a..a {
                for y_off in 0..over {
                    let radius = if ellipse {
                        self.radius_ellipse(y_off, over, width)
                    } else {
                        self.radius_round(rng, y_off, over, width)
                    };
                    if ellipse || xo < radius {
                        self.gen_block(
                            r,
                            rng,
                            origin,
                            over,
                            xo,
                            y_off,
                            zo,
                            radius,
                            a,
                            ellipse,
                            ellipse_c,
                            shape_angle,
                            snow_top,
                        );
                    }
                }
            }
        }
        self.smooth(r, origin, width, over, ellipse, ellipse_a);
        for xo in -a..a {
            for zo in -a..a {
                let mut y_off = -1;
                while y_off > -under {
                    let new_a = if ellipse {
                        ceil_f(a as f32 * (1.0f32 - sq(y_off) / (under as f32 * 8.0f32)))
                    } else {
                        a
                    };
                    let radius = self.radius_steep(rng, -y_off, under, width);
                    if xo < radius {
                        self.gen_block(
                            r,
                            rng,
                            origin,
                            under,
                            xo,
                            y_off,
                            zo,
                            radius,
                            new_a,
                            ellipse,
                            ellipse_c,
                            shape_angle,
                            snow_top,
                        );
                    }
                    y_off -= 1;
                }
            }
        }
        let do_cut = if ellipse {
            rng.next_double() > 0.1
        } else {
            rng.next_double() > 0.7
        };
        if do_cut {
            self.cut_out(
                rng,
                r,
                width,
                over,
                origin,
                ellipse,
                ellipse_a,
                shape_angle,
                ellipse_c,
            );
        }
        true
    }
}

/// The blue ice feature.
pub struct BlueIce;

impl Feature for BlueIce {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        if o.y > r.sea_level - 1 {
            return false;
        }
        if !ids().water.is(r.get(o)) && !ids().water.is(r.get(o.below())) {
            return false;
        }
        let found = DIRS
            .iter()
            .any(|d| *d != Dir::Down && ids().packed_ice.is(r.get(o.rel(*d))));
        if !found {
            return false;
        }
        r.set(o, ids().blue_ice.def);
        for _ in 0..200 {
            let y_off = rng.next_int_bound(5) - rng.next_int_bound(6);
            let mut xz = 3;
            if y_off < 2 {
                xz += y_off / 2;
            }
            if xz >= 1 {
                let dx = rng.next_int_bound(xz) - rng.next_int_bound(xz);
                let dz = rng.next_int_bound(xz) - rng.next_int_bound(xz);
                let pp = o.off(dx, y_off, dz);
                let s = r.get(pp);
                if block_states::is_air(s)
                    || ids().water.is(s)
                    || ids().packed_ice.is(s)
                    || ids().ice.is(s)
                {
                    for d in DIRS {
                        if ids().blue_ice.is(r.get(pp.rel(d))) {
                            r.set(pp, ids().blue_ice.def);
                            break;
                        }
                    }
                }
            }
        }
        true
    }
}

struct IceSpike {
    state: u32,
    can_place_on: Pred,
    can_replace: Pred,
}

/// Parses the ice spike feature.
pub fn parse_spike(v: &Value) -> Arc<dyn Feature> {
    Arc::new(IceSpike {
        state: block_states::state_from_json(&v["state"]),
        can_place_on: Pred::parse(&v["can_place_on"]),
        can_replace: Pred::parse(&v["can_replace"]),
    })
}

impl Feature for IceSpike {
    fn place(&self, r: &mut Region, rng: &mut Rng, mut origin: Pos) -> bool {
        while r.is_air(origin) && origin.y > r.min_y + 2 {
            origin = origin.below();
        }
        if !self.can_place_on.test(r, origin) {
            return false;
        }
        origin = origin.above_n(rng.next_int_bound(4));
        let height = rng.next_int_bound(4) + 7;
        let width = height / 4 + rng.next_int_bound(2);
        if width > 1 && rng.next_int_bound(60) == 0 {
            origin = origin.above_n(10 + rng.next_int_bound(30));
        }
        for y_off in 0..height {
            let scale = (1.0f32 - y_off as f32 / height as f32) * width as f32;
            let nw = ceil_f(scale);
            for xo in -nw..=nw {
                let dx = xo.abs() as f32 - 0.25f32;
                for zo in -nw..=nw {
                    let dz = zo.abs() as f32 - 0.25f32;
                    if ((xo == 0 && zo == 0) || !(dx * dx + dz * dz > scale * scale))
                        && ((xo != -nw && xo != nw && zo != -nw && zo != nw)
                            || !(rng.next_float() > 0.75f32))
                    {
                        let pos = origin.off(xo, y_off, zo);
                        let s = r.get(pos);
                        if block_states::is_air(s) || self.can_replace.test(r, pos) {
                            r.set(pos, self.state);
                        }
                        if y_off != 0 && nw > 1 {
                            let neg = origin.off(xo, -y_off, zo);
                            let s = r.get(neg);
                            if block_states::is_air(s) || self.can_replace.test(r, neg) {
                                r.set(neg, self.state);
                            }
                        }
                    }
                }
            }
        }
        let pillar = (width - 1).clamp(0, 1);
        for xo in -pillar..=pillar {
            for zo in -pillar..=pillar {
                let mut cursor = origin.off(xo, -1, zo);
                let mut run = 50;
                if xo.abs() == 1 && zo.abs() == 1 {
                    run = rng.next_int_bound(5);
                }
                while cursor.y > 50 {
                    let s = r.get(cursor);
                    if !block_states::is_air(s)
                        && !self.can_replace.test(r, cursor)
                        && s != self.state
                    {
                        break;
                    }
                    r.set(cursor, self.state);
                    cursor = cursor.below();
                    run -= 1;
                    if run <= 0 {
                        cursor = cursor.below_n(rng.next_int_bound(5) + 1);
                        run = rng.next_int_bound(5);
                    }
                }
            }
        }
        true
    }
}
