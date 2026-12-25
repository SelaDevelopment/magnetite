// How wide and tall entities are.

use crate::Body;
use crate::entity::{Entity, Level};
use crate::math::{Aabb, Vec3, mth};
use magnetite_data::entities::{self, EntityTypeInfo};
use magnetite_data::entity_data::{entity, interaction, phantom, pufferfish, salmon};
use magnetite_protocol::types::MetaValue;

/// Pose ids of the entity pose slot.
pub mod pose {
    pub const STANDING: i32 = 0;
    pub const FALL_FLYING: i32 = 1;
    pub const SLEEPING: i32 = 2;
    pub const SWIMMING: i32 = 3;
    pub const SPIN_ATTACK: i32 = 4;
    pub const CROUCHING: i32 = 5;
    pub const LONG_JUMPING: i32 = 6;
    pub const CROAKING: i32 = 8;
    pub const USING_TONGUE: i32 = 9;
    pub const DYING: i32 = 7;
    pub const SITTING: i32 = 10;
    pub const EMERGING: i32 = 13;
    pub const DIGGING: i32 = 14;
}

/// Width, height and eye height of an entity.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
    pub eye: f32,
    /// Where an open shell points and how far it reaches.
    pub shell: Option<(u8, f32)>,
}

/// Widest and tallest body in blocks.
const LARGEST: f32 = 256.0;
const ASLEEP: Size = Size::new(0.2, 0.2, 0.2);

impl Size {
    const fn new(width: f32, height: f32, eye: f32) -> Self {
        Self {
            width,
            height,
            eye,
            shell: None,
        }
    }

    /// The size of a grown entity of a type.
    pub fn of(kind: &EntityTypeInfo) -> Self {
        Self::new(kind.width, kind.height, kind.eye_height)
    }

    /// The size of a grown entity of a type id.
    pub fn of_id(kind: u32) -> Self {
        entities::by_id(kind).map_or_else(Self::default, Self::of)
    }

    fn scale(self, by: f32) -> Self {
        Self {
            shell: self.shell,
            ..Self::new(self.width * by, self.height * by, self.eye * by)
        }
    }

    // Shrinks a body that is larger than bodies may be.
    fn bounded(self) -> Self {
        let most = self.width.max(self.height);
        if most > LARGEST {
            self.scale(LARGEST / most)
        } else {
            self
        }
    }

    /// The box of this size standing on a point.
    pub fn at(self, feet: Vec3) -> Aabb {
        match self.shell {
            Some((dir, reach)) => {
                let out = crate::mob::along(dir, f64::from(reach) * f64::from(self.width));
                Aabb::of_entity(feet, self.width, self.width).expand_towards(out)
            }
            None => Aabb::of_entity(feet, self.width, self.height),
        }
    }
}

pub(crate) fn short(kind: &EntityTypeInfo) -> &'static str {
    kind.name.strip_prefix("minecraft:").unwrap_or(kind.name)
}

/// How much smaller a baby of a type is when nothing else says its size.
pub fn age_scale(kind: &EntityTypeInfo) -> f32 {
    match short(kind) {
        "armadillo" | "camel" => 0.6,
        "dolphin" => 0.65,
        "goat" => 0.55,
        "turtle" => 0.3,
        "happy_ghast" => 0.2375,
        _ => 0.5,
    }
}

/// The size of a baby of a type.
pub fn baby_size(kind: &EntityTypeInfo) -> Size {
    let part = |by: f32| Size::of(kind).scale(by);
    let eyes = |by: f32, eye: f32| Size { eye, ..part(by) };
    match short(kind) {
        "armadillo" => eyes(0.6, 0.21875),
        "axolotl" => Size::new(0.375, 0.21, 0.09375),
        "camel" => Size::new(0.95, 1.4, 1.38),
        "chicken" => Size::new(0.3, 0.4, 0.28125),
        "cow" | "mooshroom" => Size::new(0.45, 0.7, 0.69),
        "dolphin" => eyes(0.65, 0.09375),
        "horse" | "skeleton_horse" | "zombie_horse" => part(0.7),
        "cat" | "ocelot" => Size::new(0.3, 0.35, 0.34375),
        "fox" => eyes(0.6, 0.34375),
        "goat" => Size::new(0.45, 0.65, 0.59375),
        "happy_ghast" => eyes(0.2375, 0.46875),
        "panda" => eyes(0.5, 0.28125),
        "pig" => Size::new(0.45, 0.45, 0.40625),
        "polar_bear" => Size::new(0.7, 0.7, 0.34375),
        "rabbit" => Size::new(0.24, 0.4, 0.39),
        "sheep" => Size::new(0.45, 0.65, 0.65625),
        "squid" | "glow_squid" => Size::new(0.5, 0.5, 0.37),
        "wolf" => Size::new(0.3, 0.425, 0.34375),
        "armor_stand" => eyes(0.5, 0.9875),
        "strider" => Size::new(0.45, 0.85, 0.4375),
        "hoglin" | "zoglin" => Size::new(0.75, 0.85, 0.625),
        "piglin" | "zombified_piglin" => Size::new(0.49, 0.98, 0.78),
        "zombie" | "drowned" | "frostbite" => Size::new(0.49, 0.98, 0.775),
        "husk" => Size::new(0.49, 0.98, 0.825),
        "zombie_villager" => Size::new(0.49, 0.98, 0.67),
        "villager" => Size::new(0.49, 0.98, 0.63),
        _ => part(age_scale(kind)),
    }
}

/// The size of a player in a pose.
pub fn player_size(pose: i32) -> Size {
    match pose {
        pose::SLEEPING => ASLEEP,
        pose::FALL_FLYING | pose::SWIMMING | pose::SPIN_ATTACK => Size::new(0.6, 0.6, 0.4),
        pose::CROUCHING => Size::new(0.6, 1.5, 1.27),
        pose::DYING => Size::new(0.2, 0.2, 1.62),
        _ => Size::new(0.6, 1.8, 1.62),
    }
}

impl<P> Entity<P> {
    /// The id of the pose the entity shows.
    pub fn pose(&self) -> i32 {
        match self.meta.get(entity::DATA_POSE.index) {
            Some(MetaValue::Pose(p)) => *p,
            _ => pose::STANDING,
        }
    }

    /// Takes another pose and tells plugins about it.
    pub fn take_pose(&mut self, pose: i32) {
        if self.pose() == pose || self.plugin_state().is_some_and(|p| p.fixed_pose) {
            return;
        }
        crate::entity_hooks::new_pose(self, pose);
        self.meta
            .set(entity::DATA_POSE.index, MetaValue::Pose(pose));
    }

    pub(crate) fn meta_number(&self, index: u8, unset: i32) -> i32 {
        match self.meta.get(index) {
            Some(MetaValue::Int(v)) => *v,
            _ => unset,
        }
    }

    /// How large the entity is now.
    pub fn size(&self) -> Size {
        self.size_in(self.pose())
    }

    /// How large the entity would be in a pose.
    pub fn size_in(&self, pose: i32) -> Size {
        let size = match &self.body {
            Body::Player(_) => player_size(pose),
            Body::Mob(_) if pose == pose::SLEEPING => ASLEEP,
            Body::Mob(_) => self.mob_size(pose),
            _ if self.is_marker() => return Size::default(),
            _ if self.is_small() => baby_size(self.kind),
            _ if self.kind.name == "minecraft:interaction" => {
                let side = |index| match self.meta.get(index) {
                    Some(MetaValue::Float(v)) => *v,
                    _ => 1.0,
                };
                let height = side(interaction::DATA_HEIGHT_ID.index);
                let width = side(interaction::DATA_WIDTH_ID.index);
                return Size::new(width, height, height * 0.85);
            }
            _ => Size::of(self.kind),
        };
        let avatar = self.is_player() || self.kind.name == "minecraft:mannequin";
        let fixed = pose == pose::SLEEPING || pose == pose::DYING && avatar;
        if fixed || self.scale == 1.0 {
            size
        } else {
            size.scale(self.scale).bounded()
        }
    }

    fn mob_size(&self, pose: i32) -> Size {
        let Some(m) = self.mob() else {
            return Size::of(self.kind);
        };
        let young = self.is_young();
        let size = if young {
            baby_size(self.kind)
        } else {
            Size::of(self.kind)
        };
        if m.x.size > 1 {
            return Size::of(self.kind).scale(m.x.size as f32);
        }
        match m.x.name {
            "mannequin" => player_size(pose),
            // A digging sniffer lowers its box.
            "sniffer" if self.sniffer_digs() => {
                let low = Size::new(self.kind.width, self.kind.height - 0.4, 0.81);
                if young { low.scale(0.5) } else { low }
            }
            "camel" | "camel_husk" if pose == pose::SITTING => {
                if young {
                    Size::new(0.95, 0.425, 0.41)
                } else {
                    Size::new(self.kind.width, self.kind.height - 1.43, 0.845)
                }
            }
            "goat" if pose == pose::LONG_JUMPING => size.scale(0.7),
            "shulker" => {
                let taller = self.shell_height();
                Size {
                    height: size.height * taller,
                    eye: size.eye * taller,
                    shell: Some(self.shell_reach()),
                    ..size
                }
            }
            "pufferfish" => size.scale(match self.meta_number(pufferfish::PUFF_STATE.index, 0) {
                0 => 0.5,
                1 => 0.7,
                _ => 1.0,
            }),
            "salmon" => size.scale(match self.meta_number(salmon::DATA_TYPE.index, 1) {
                0 => 0.5,
                2 => 1.5,
                _ => 1.0,
            }),
            "phantom" => {
                size.scale(1.0 + 0.15 * self.meta_number(phantom::ID_SIZE.index, 0) as f32)
            }
            "warden" if matches!(pose, pose::EMERGING | pose::DIGGING) => Size {
                height: 1.0,
                ..size
            },
            _ => size,
        }
    }

    // Moves a mob that grew out of the blocks its larger box would reach into.
    pub(crate) fn make_room(&mut self, level: &impl Level) {
        let now = self.size();
        let was = std::mem::replace(&mut self.sized, now);
        let grew = now.width > was.width || now.height > was.height;
        let shell = now.shell.is_some();
        if !grew || shell || was == Size::default() || now.width > 4.0 || now.height > 4.0 {
            return;
        }
        let center = self.pos + Vec3::new(0.0, f64::from(was.height) / 2.0, 0.0);
        let wider = f64::from((now.width - was.width).max(0.0)) + 1.0e-6;
        let taller = f64::from((now.height - was.height).max(0.0)) + 1.0e-6;
        let whole = [now.width, now.height].map(f64::from);
        if let Some(p) = self.free_center(level, center, [wider, taller], whole) {
            self.pos = p - Vec3::new(0.0, whole[1] / 2.0, 0.0);
        } else if now.width > was.width && now.height > was.height {
            let low = [whole[0], f64::from(was.height)];
            if let Some(p) = self.free_center(level, center, [wider, 1.0e-6], low) {
                self.pos = p - Vec3::new(0.0, low[1] / 2.0 - 1.0e-6, 0.0);
            }
        }
    }

    // The closest point to a center.
    fn free_center(
        &self,
        level: &impl Level,
        center: Vec3,
        slack: [f64; 2],
        size: [f64; 2],
    ) -> Option<Vec3> {
        let half = Vec3::new(slack[0] / 2.0, slack[1] / 2.0, slack[0] / 2.0);
        let (lo, hi) = (center - half, center + half);
        let around = Aabb::new(lo, hi).inflate(size[0], size[1], size[0]);
        let walls: Vec<Aabb> = crate::physics::collect_boxes_for(level, &around, &self.shaper())
            .into_iter()
            .map(|b| b.inflate(size[0] / 2.0, size[1] / 2.0, size[0] / 2.0))
            .collect();
        closest_outside(center, [lo, hi].map(Vec3::to_array), &walls)
    }
}

// The point of a box closest to a center that lies inside none of the walls.
fn closest_outside(center: Vec3, [lo, hi]: [[f64; 3]; 2], walls: &[Aabb]) -> Option<Vec3> {
    const EDGE: f64 = 1.0e-7;
    let walls: Vec<[[f64; 3]; 2]> = walls
        .iter()
        .map(|b| [b.min.to_array(), b.max.to_array()])
        .filter(|[a, b]| (0..3).all(|i| a[i] + EDGE < hi[i] && b[i] > lo[i] + EDGE))
        .collect();
    let center = center.to_array();
    // The walls cut each side of the box into pieces that are free or taken as a whole.
    let cuts: [Vec<f64>; 3] = std::array::from_fn(|i| {
        let mut c = vec![lo[i], hi[i]];
        let faces = walls.iter().flat_map(|w| [w[0][i], w[1][i]]);
        c.extend(faces.filter(|v| *v > lo[i] && *v < hi[i]));
        c.sort_by(f64::total_cmp);
        c.dedup();
        c
    });
    let mut best: Option<(f64, [f64; 3])> = None;
    for x in cuts[0].windows(2) {
        for y in cuts[1].windows(2) {
            for z in cuts[2].windows(2) {
                let piece = [x, y, z];
                let middle: [f64; 3] = std::array::from_fn(|i| (piece[i][0] + piece[i][1]) / 2.0);
                if walls
                    .iter()
                    .any(|w| (0..3).all(|i| middle[i] > w[0][i] && middle[i] < w[1][i]))
                {
                    continue;
                }
                let p: [f64; 3] =
                    std::array::from_fn(|i| mth::clamp(center[i], piece[i][0], piece[i][1]));
                let d: f64 = (0..3).map(|i| (p[i] - center[i]).powi(2)).sum();
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, p));
                }
            }
        }
    }
    best.map(|(_, p)| Vec3::from_array(p))
}

#[cfg(test)]
#[path = "size_tests.rs"]
mod tests;
