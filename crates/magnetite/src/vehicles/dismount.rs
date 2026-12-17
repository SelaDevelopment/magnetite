// Where riders land when they get off.

use super::riding::{View, peek};
use crate::game::{Game, GameEntity};
use magnetite_block::state::{flag, name};
use magnetite_block::ticking::in_tag;
use magnetite_data::blocks::{self, Fluid};
use magnetite_entity::mob::nbt::is_animal;
use magnetite_entity::{Aabb, BlockView, Ext, Shaper, Size, Vec3, collect_boxes_for, mth, pose};
use magnetite_protocol::types::MetaValue;

// Steps to the south and then clockwise.
const SIDES: [[i32; 2]; 4] = [[0, 1], [-1, 0], [0, -1], [1, 0]];
const RADIAN: f32 = 0.017_453_292;
const CLEARANCE: f64 = 9.999_999_747_378_752e-6;
const PLAYER_POSES: [i32; 3] = [pose::STANDING, pose::CROUCHING, pose::SWIMMING];
// Riders up to this size look for free space around them.
const SMALL: f32 = 4.0;

// How a vehicle lets its riders off.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Boat,
    Cart { flipped: bool },
    Horse,
    Strider,
    Beast,
    Top,
}

struct Ride {
    way: Way,
    pos: Vec3,
    width: f64,
    top: f64,
    yaw: f32,
}

struct Rider {
    // The poses it tries and its size in each.
    poses: Vec<(i32, Size)>,
    width: f64,
    yaw: f32,
    left_handed: bool,
    shaper: Shaper,
}

/// A place for a rider and the pose it fits there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Landing {
    pub at: Vec3,
    pub pose: Option<i32>,
}

struct Ground<'a> {
    view: View<'a>,
    center: [f64; 2],
    size: f64,
}

impl Ground<'_> {
    fn inside_border(&self, area: &Aabb) -> bool {
        if self.size <= 0.0 {
            return true;
        }
        let half = self.size / 2.0;
        let holds = |v: f64, c: f64| v >= c - half && v < c + half;
        let edge = 1.0e-5;
        holds(area.min.x, self.center[0])
            && holds(area.min.z, self.center[1])
            && holds(area.max.x - edge, self.center[0])
            && holds(area.max.z - edge, self.center[1])
    }

    fn fits(&self, at: Vec3, width: f32, height: f32, s: &Shaper) -> bool {
        let area = Aabb::of_entity(at, width, height);
        collect_boxes_for(&self.view, &area, s).is_empty() && self.inside_border(&area)
    }

    // Height of the floor in a cell when it can be stood on.
    fn floor(&self, [x, y, z]: [i32; 3], climbs: bool) -> Option<f64> {
        let top = |y: i32| {
            let state = self.view.block(x, y, z);
            let open = climbs && climbable(state);
            let boxes = blocks::collision_boxes(state).iter().filter(|_| !open);
            boxes.map(|b| b[4]).reduce(f64::max)
        };
        let height = match top(y) {
            Some(t) => t,
            None => top(y - 1).filter(|t| *t >= 1.0)? - 1.0,
        };
        (height < 1.0).then_some(height)
    }

    // Height of the first block over a cell.
    fn ceiling(&self, [x, y, z]: [i32; 3], blocks: i32) -> f64 {
        (0..blocks)
            .find_map(|up| {
                let boxes = blocks::collision_boxes(self.view.block(x, y + up, z));
                let low = boxes.iter().map(|b| b[1]).reduce(f64::min)?;
                Some(f64::from(y + up) + low)
            })
            .unwrap_or(f64::INFINITY)
    }
}

// Ladders and open trapdoors are no floor.
fn climbable(state: u32) -> bool {
    in_tag(state, "minecraft:climbable")
        || name(state).ends_with("_trapdoor") && flag(state, "open")
}

fn facing(yaw: f32) -> usize {
    (mth::floor(f64::from(yaw) / 90.0 + 0.5) & 3) as usize
}

// Sides first and then behind and in front.
fn around(facing: usize) -> [[i32; 2]; 8] {
    let side = |turns: usize| SIDES[(facing + turns) & 3];
    let (front, right, back, left) = (side(0), side(1), side(2), side(3));
    let add = |a: [i32; 2], b: [i32; 2]| [a[0] + b[0], a[1] + b[1]];
    [
        right,
        left,
        add(back, right),
        add(back, left),
        add(front, right),
        add(front, left),
        back,
        front,
    ]
}

// The step that takes a rider out of the box of its vehicle.
fn escape(vehicle: f64, rider: f64, yaw: f32) -> [f64; 2] {
    let distance = (vehicle + rider + CLEARANCE) / 2.0;
    let angle = f64::from(yaw * RADIAN);
    let (x, z) = (-mth::sin(angle), mth::cos(angle));
    let scale = f64::from(x.abs().max(z.abs()));
    [
        f64::from(x) * distance / scale,
        f64::from(z) * distance / scale,
    ]
}

fn cell(x: f64, y: f64, z: f64) -> [i32; 3] {
    [mth::floor(x), mth::floor(y), mth::floor(z)]
}

fn on_floor([x, y, z]: [i32; 3], height: f64) -> Vec3 {
    Vec3::new(
        f64::from(x) + 0.5,
        f64::from(y) + height,
        f64::from(z) + 0.5,
    )
}

fn off_boat(g: &Ground<'_>, v: &Ride, r: &Rider) -> Option<Landing> {
    let wide = v.width * f64::from(std::f32::consts::SQRT_2);
    let step = escape(wide, r.width, r.yaw);
    let (x, z) = (v.pos.x + step[0], v.pos.z + step[1]);
    let at = cell(x, v.top, z);
    let below = [at[0], at[1] - 1, at[2]];
    if blocks::fluid(g.view.block(below[0], below[1], below[2])) == Fluid::Water {
        return None;
    }
    let spots: Vec<Vec3> = [at, below]
        .into_iter()
        .filter_map(|c| Some(Vec3::new(x, f64::from(c[1]) + g.floor(c, false)?, z)))
        .collect();
    r.poses.iter().find_map(|&(pose, size)| {
        let fits = |at: &&Vec3| g.fits(**at, size.width, size.height, &r.shaper);
        let at = *spots.iter().find(fits)?;
        Some(Landing {
            at,
            pose: Some(pose),
        })
    })
}

fn off_cart(g: &Ground<'_>, v: &Ride, r: &Rider, flipped: bool) -> Option<Landing> {
    let turns = if flipped { 3 } else { 1 };
    let sides = around(facing(v.yaw) + turns);
    let [x, y, z] = cell(v.pos.x, v.pos.y, v.pos.z);
    for &(pose, size) in &r.poses {
        let heights: &[i32] = if pose == pose::SWIMMING {
            &[0, 1]
        } else {
            &[0, 1, -1]
        };
        for up in heights {
            for side in sides {
                let c = [x + side[0], y + up, z + side[1]];
                let Some(floor) = g.floor(c, true) else {
                    continue;
                };
                let at = on_floor(c, floor);
                if g.fits(at, size.width.min(1.0), size.height, &r.shaper) {
                    return Some(Landing {
                        at,
                        pose: Some(pose),
                    });
                }
            }
        }
    }
    let over = [x, mth::floor(v.top), z];
    let pose = r.poses.iter().find(|(_, size)| {
        let height = f64::from(size.height);
        let blocks = (v.top - f64::from(over[1]) + height).ceil() as i32;
        v.top + height <= g.ceiling(over, blocks)
    });
    Some(Landing {
        at: Vec3::new(v.pos.x, v.top, v.pos.z),
        pose: pose.map(|p| p.0),
    })
}

fn off_beast(g: &Ground<'_>, v: &Ride, r: &Rider) -> Option<Landing> {
    let [x, y, z] = cell(v.pos.x, v.pos.y, v.pos.z);
    let sides = around(facing(v.yaw));
    r.poses.iter().find_map(|&(pose, size)| {
        sides.iter().find_map(|side| {
            let c = [x + side[0], y, z + side[1]];
            let at = on_floor(c, g.floor(c, false)?);
            let fits = g.fits(at, size.width, size.height, &r.shaper);
            fits.then_some(Landing {
                at,
                pose: Some(pose),
            })
        })
    })
}

// The main hand side of a horse comes first.
fn off_horse(g: &Ground<'_>, v: &Ride, r: &Rider) -> Landing {
    let hand = if r.left_handed { -90.0 } else { 90.0 };
    let limit = v.top + 0.75;
    let beside = |turn: f32| {
        let step = escape(v.width, r.width, v.yaw + turn);
        let (x, z) = (v.pos.x + step[0], v.pos.z + step[1]);
        let start = cell(x, v.pos.y, z);
        r.poses.iter().find_map(|&(pose, size)| {
            let mut c = start;
            loop {
                let state = g.view.block(c[0], c[1], c[2]);
                let tall = blocks::collision_boxes(state)
                    .iter()
                    .any(|b| f64::from(c[1]) + b[4] > limit);
                if tall {
                    return None;
                }
                if let Some(floor) = g.floor(c, false) {
                    let at = Vec3::new(x, f64::from(c[1]) + floor, z);
                    if at.y <= limit && g.fits(at, size.width, size.height, &r.shaper) {
                        return Some(Landing {
                            at,
                            pose: Some(pose),
                        });
                    }
                }
                c[1] += 1;
                if f64::from(c[1]) >= limit {
                    return None;
                }
            }
        })
    };
    beside(hand).or_else(|| beside(-hand)).unwrap_or(Landing {
        at: v.pos,
        pose: None,
    })
}

fn off_strider(g: &Ground<'_>, v: &Ride, r: &Rider) -> Option<Landing> {
    let mut cells: Vec<[i32; 3]> = Vec::new();
    for turn in [0.0, -22.5, 22.5, -45.0, 45.0] {
        let step = escape(v.width, r.width, r.yaw + turn);
        let mut c = cell(v.pos.x + step[0], v.top, v.pos.z + step[1]);
        let mut y = v.top;
        while y > v.pos.y - 0.5 {
            if !cells.contains(&c) {
                cells.push(c);
            }
            c[1] -= 1;
            y -= 1.0;
        }
    }
    cells.into_iter().find_map(|c| {
        if blocks::fluid(g.view.block(c[0], c[1], c[2])) == Fluid::Lava {
            return None;
        }
        let at = on_floor(c, g.floor(c, false)?);
        let fits = |p: &&(i32, Size)| g.fits(at, p.1.width, p.1.height, &r.shaper);
        let pose = r.poses.iter().find(fits)?.0;
        Some(Landing {
            at,
            pose: Some(pose),
        })
    })
}

// The free spot nearest to a rider that may stand inside blocks.
fn squeeze(g: &Ground<'_>, at: Vec3, size: Size, s: &Shaper) -> Vec3 {
    if size.width > SMALL || size.height > SMALL {
        return at;
    }
    let (w, h) = (f64::from(size.width), f64::from(size.height));
    let center = [at.x, at.y + h / 2.0, at.z];
    let half = [w / 2.0, h / 2.0, w / 2.0];
    let low: [f64; 3] = std::array::from_fn(|i| center[i] - half[i]);
    let high: [f64; 3] = std::array::from_fn(|i| center[i] + half[i]);
    let area = Aabb {
        min: Vec3::from_array(low),
        max: Vec3::from_array(high),
    };
    let walls: Vec<[[f64; 2]; 3]> = collect_boxes_for(&g.view, &area.inflate(w, h, w), s)
        .iter()
        .filter(|b| g.inside_border(b))
        .map(|b| {
            let (min, max) = (b.min.to_array(), b.max.to_array());
            std::array::from_fn(|i| [min[i] - half[i], max[i] + half[i]])
        })
        .collect();
    let cuts: [Vec<f64>; 3] = std::array::from_fn(|i| {
        let inner = walls.iter().flat_map(|b| b[i]);
        let mut v: Vec<f64> = inner.filter(|c| *c > low[i] && *c < high[i]).collect();
        v.extend([low[i], high[i]]);
        v.sort_by(f64::total_cmp);
        v.dedup();
        v
    });
    let mut best: Option<(f64, [f64; 3])> = None;
    for x in cuts[0].windows(2) {
        for y in cuts[1].windows(2) {
            for z in cuts[2].windows(2) {
                let part = [x, y, z];
                let taken = walls.iter().any(|b| {
                    (0..3).all(|i| {
                        let middle = f64::midpoint(part[i][0], part[i][1]);
                        middle > b[i][0] && middle < b[i][1]
                    })
                });
                if taken {
                    continue;
                }
                let p: [f64; 3] = std::array::from_fn(|i| center[i].clamp(part[i][0], part[i][1]));
                let far: f64 = (0..3).map(|i| (p[i] - center[i]).powi(2)).sum();
                if best.is_none_or(|(d, _)| far < d) {
                    best = Some((far, p));
                }
            }
        }
    }
    best.map_or(at, |(_, p)| Vec3::new(p[0], p[1] - h / 2.0, p[2]))
}

fn way_of(v: &GameEntity) -> Way {
    match v.ext() {
        Some(Ext::Boat(_)) => return Way::Boat,
        Some(Ext::Cart(c)) => return Way::Cart { flipped: c.flipped },
        _ => {}
    }
    match v.kind.name {
        "minecraft:happy_ghast" => Way::Top,
        "minecraft:strider" => Way::Strider,
        _ if crate::host_species::horse_like(v) => Way::Horse,
        kind if is_animal(kind) => Way::Beast,
        _ => Way::Top,
    }
}

fn left_handed(e: &GameEntity) -> bool {
    use magnetite_data::entity_data::{avatar, mob};
    if e.is_player() {
        let hand = e.meta.get(avatar::DATA_PLAYER_MAIN_HAND.index);
        return matches!(hand, Some(MetaValue::HumanoidArm(0)));
    }
    let flags = e.meta.get(mob::DATA_MOB_FLAGS_ID.index);
    e.mob().is_some() && matches!(flags, Some(MetaValue::Byte(b)) if b & 2 != 0)
}

/// Where a rider lands when it leaves a vehicle. None when it stays where it is.
pub(super) fn landing(game: &mut Game, vehicle: i32, rider: i32) -> Option<Landing> {
    let (v, p) = (peek(game, vehicle)?, peek(game, rider)?);
    if !magnetite_entity::is_living_kind(p.kind.id) {
        return None;
    }
    let ride = Ride {
        way: way_of(v),
        pos: v.pos,
        width: f64::from(v.size().width),
        top: v.bbox().max.y,
        yaw: v.yaw,
    };
    let poses: &[i32] = if p.is_player() {
        &PLAYER_POSES
    } else {
        &PLAYER_POSES[..1]
    };
    let (at, size, gone) = (p.pos, p.size(), v.removed);
    let rider = Rider {
        poses: poses.iter().map(|&i| (i, p.size_in(i))).collect(),
        width: f64::from(size.width),
        yaw: p.yaw,
        left_handed: left_handed(p),
        shaper: crate::entities::shaper_of(p),
    };
    let info = game.world_info();
    let (center, side) = (info.border_center, info.border_size);
    let found = game.with_level(|l| {
        let ground = Ground {
            view: View(&*l),
            center,
            size: side,
        };
        let [x, y, z] = cell(ride.pos.x, ride.pos.y, ride.pos.z);
        if gone || in_tag(ground.view.block(x, y, z), "minecraft:portals") {
            let from = Vec3::new(at.x, at.y.max(ride.pos.y), at.z);
            return Some(Landing {
                at: squeeze(&ground, from, size, &rider.shaper),
                pose: None,
            });
        }
        match ride.way {
            Way::Boat => off_boat(&ground, &ride, &rider),
            Way::Cart { flipped } => off_cart(&ground, &ride, &rider, flipped),
            Way::Horse => Some(off_horse(&ground, &ride, &rider)),
            Way::Strider => off_strider(&ground, &ride, &rider),
            Way::Beast => off_beast(&ground, &ride, &rider),
            Way::Top => None,
        }
    });
    Some(found.unwrap_or(Landing {
        at: Vec3::new(ride.pos.x, ride.top, ride.pos.z),
        pose: None,
    }))
}

#[cfg(test)]
#[path = "dismount_tests.rs"]
mod tests;
