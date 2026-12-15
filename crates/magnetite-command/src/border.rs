use crate::outbox::Outbox;
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{
    InitializeBorder, SetBorderCenter, SetBorderLerpSize, SetBorderSize, SetBorderWarningDelay,
    SetBorderWarningDistance,
};

/// Largest border size.
pub const MAX_SIZE: f64 = 5.9999968E7;
/// Largest center coordinate.
pub const MAX_CENTER: f64 = 2.9999984E7;
/// Dimension id of the overworld.
pub const OVERWORLD: &str = "minecraft:overworld";

/// Border growth state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Not moving.
    Stationary,
    Growing,
    Shrinking,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Extent {
    Fixed(f64),
    Moving {
        from: f64,
        to: f64,
        duration: f64,
        progress: i64,
        size: f64,
        previous: f64,
    },
}

#[derive(Debug, Clone)]
pub struct WorldBorder {
    pub center_x: f64,
    pub center_z: f64,
    /// Damage per block beyond the safe zone.
    pub damage_per_block: f64,
    /// Blocks beyond the border without damage.
    pub safe_zone: f64,
    /// Warning distance in blocks.
    pub warning_blocks: i32,
    /// Warning time in ticks.
    pub warning_time: i32,
    /// Largest coordinate the border can reach.
    pub absolute_max: i32,
    extent: Extent,
    /// Packets to send to everyone.
    pub out: Outbox,
    /// Set when saved data changed.
    pub dirty: bool,
    // The world plugins hear about.
    world: i32,
}

impl Default for WorldBorder {
    fn default() -> Self {
        Self {
            center_x: 0.0,
            center_z: 0.0,
            damage_per_block: 0.2,
            safe_zone: 5.0,
            warning_blocks: 5,
            warning_time: 300,
            absolute_max: 29999984,
            extent: Extent::Fixed(MAX_SIZE),
            out: Outbox::default(),
            dirty: false,
            world: 0,
        }
    }
}

impl WorldBorder {
    /// The border of a dimension that has none yet.
    pub fn of(dim: &str) -> Self {
        Self {
            world: magnetite_data::dims::id_of(dim).map_or(0, i32::from),
            ..Self::default()
        }
    }

    /// Current size.
    pub fn size(&self) -> f64 {
        match self.extent {
            Extent::Fixed(s) => s,
            Extent::Moving { size, .. } => size,
        }
    }

    /// Ticks left in the current resize.
    pub fn lerp_time(&self) -> i64 {
        match self.extent {
            Extent::Fixed(_) => 0,
            Extent::Moving { progress, .. } => progress,
        }
    }

    /// Size the border is heading to.
    pub fn lerp_target(&self) -> f64 {
        match self.extent {
            Extent::Fixed(s) => s,
            Extent::Moving { to, .. } => to,
        }
    }

    /// Growth state.
    pub fn status(&self) -> Status {
        match self.extent {
            Extent::Fixed(_) => Status::Stationary,
            Extent::Moving { from, to, .. } => {
                if to < from {
                    Status::Shrinking
                } else {
                    Status::Growing
                }
            }
        }
    }

    fn half(&self) -> f64 {
        let size = match self.extent {
            Extent::Fixed(s) => s,
            Extent::Moving { size, .. } => size,
        };
        size / 2.0
    }

    fn clamp(&self, v: f64) -> f64 {
        let m = self.absolute_max as f64;
        match self.extent {
            Extent::Fixed(_) => v.clamp(-m, m),
            Extent::Moving { .. } => v.clamp(-m, m),
        }
    }

    /// West edge.
    pub fn min_x(&self) -> f64 {
        self.clamp(self.center_x - self.half())
    }

    /// North edge.
    pub fn min_z(&self) -> f64 {
        self.clamp(self.center_z - self.half())
    }

    /// East edge.
    pub fn max_x(&self) -> f64 {
        self.clamp(self.center_x + self.half())
    }

    /// South edge.
    pub fn max_z(&self) -> f64 {
        self.clamp(self.center_z + self.half())
    }

    /// Whether a point is inside the border with a margin.
    pub fn within(&self, x: f64, z: f64, margin: f64) -> bool {
        x >= self.min_x() - margin
            && x < self.max_x() + margin
            && z >= self.min_z() - margin
            && z < self.max_z() + margin
    }

    /// Distance from a point to the nearest edge.
    pub fn distance_to_border(&self, x: f64, z: f64) -> f64 {
        (x - self.min_x())
            .min(self.max_x() - x)
            .min(z - self.min_z())
            .min(self.max_z() - z)
    }

    /// Damage a player standing at a point with a bounding box width takes this tick.
    pub fn damage_at(&self, x: f64, z: f64, width: f64) -> Option<f32> {
        let half = width / 2.0;
        let inside = self.within(x - half, z - half, 0.0)
            && self.within(
                x + half - 9.999999747378752E-6,
                z + half - 9.999999747378752E-6,
                0.0,
            );
        if inside {
            return None;
        }
        let dist = self.distance_to_border(x, z) + self.safe_zone;
        if dist < 0.0 && self.damage_per_block > 0.0 {
            Some(((-dist * self.damage_per_block).floor() as f32).max(1.0))
        } else {
            None
        }
    }

    /// Sets the center. False when a plugin refused.
    pub fn set_center(&mut self, x: f64, z: f64) -> bool {
        let (mut x, mut z) = (x, z);
        let old = [self.center_x, self.center_z];
        if let Some(mut a) = hooks::fire_in(self.world, ids::BORDER_CENTER, |p| {
            p.double(old[0]).double(old[1]).double(x).double(z);
        }) {
            if a.cancelled() {
                return false;
            }
            (x, z) = (a.double().unwrap_or(x), a.double().unwrap_or(z));
        }
        self.center_x = x;
        self.center_z = z;
        self.dirty = true;
        self.out.broadcast(&SetBorderCenter { x, z });
        true
    }

    /// Sets the size at once. False when a plugin refused.
    pub fn set_size(&mut self, size: f64) -> bool {
        let from = self.size();
        let Some((size, ticks)) = self.resized(false, from, size, 0) else {
            return false;
        };
        if ticks > 0 {
            self.start_move(from, size, ticks);
            return true;
        }
        self.extent = Extent::Fixed(size);
        self.dirty = true;
        self.out.broadcast(&SetBorderSize { size });
        true
    }

    /// Starts a resize over a number of ticks. False when a plugin refused.
    pub fn lerp_size(&mut self, from: f64, to: f64, ticks: i64) -> bool {
        let Some((to, ticks)) = self.resized(from != to, from, to, ticks) else {
            return false;
        };
        self.start_move(from, to, ticks);
        true
    }

    // Size and ticks plugins agree to.
    fn resized(&self, moves: bool, from: f64, to: f64, ticks: i64) -> Option<(f64, i64)> {
        let asked = hooks::fire_in(self.world, ids::BORDER_BOUNDS, |p| {
            p.int(i32::from(moves)).double(from).double(to).long(ticks);
        });
        match asked {
            Some(a) if a.cancelled() => None,
            Some(mut a) => Some((a.double().unwrap_or(to), a.long().unwrap_or(ticks))),
            None => Some((to, ticks)),
        }
    }

    fn start_move(&mut self, from: f64, to: f64, ticks: i64) {
        self.extent = if from == to || ticks <= 0 {
            Extent::Fixed(to)
        } else {
            Extent::Moving {
                from,
                to,
                duration: ticks as f64,
                progress: ticks,
                size: from,
                previous: from,
            }
        };
        self.dirty = true;
        self.out.broadcast(&SetBorderLerpSize {
            old_size: from,
            new_size: to,
            lerp_time: ticks,
        });
    }

    /// Sets the damage per block.
    pub fn set_damage_per_block(&mut self, v: f64) {
        self.damage_per_block = v;
        self.dirty = true;
    }

    /// Sets the safe zone.
    pub fn set_safe_zone(&mut self, v: f64) {
        self.safe_zone = v;
        self.dirty = true;
    }

    /// Sets the warning time in ticks.
    pub fn set_warning_time(&mut self, t: i32) {
        self.warning_time = t;
        self.dirty = true;
        self.out.broadcast(&SetBorderWarningDelay { delay: t });
    }

    /// Sets the warning distance.
    pub fn set_warning_blocks(&mut self, b: i32) {
        self.warning_blocks = b;
        self.dirty = true;
        self.out
            .broadcast(&SetBorderWarningDistance { distance: b });
    }

    /// Advances a moving border by one tick.
    pub fn tick(&mut self) {
        if let Extent::Moving {
            from,
            to,
            duration,
            progress,
            size,
            previous,
        } = &mut self.extent
        {
            *progress -= 1;
            *previous = *size;
            let p = (*duration - *progress as f64) / *duration;
            *size = if p < 1.0 {
                *from + (*to - *from) * p
            } else {
                *to
            };
            self.dirty = true;
            if *progress <= 0 {
                let (from, to, took) = (*from, *to, *duration);
                self.extent = Extent::Fixed(to);
                hooks::fire_in(self.world, ids::BORDER_FINISH, |p| {
                    p.double(from).double(to).double(took);
                });
            }
        }
    }

    /// The packet that sets up the border for a joining player.
    pub fn init_packet(&self) -> InitializeBorder {
        InitializeBorder {
            center_x: self.center_x,
            center_z: self.center_z,
            old_size: self.size(),
            new_size: self.lerp_target(),
            lerp_time: self.lerp_time(),
            absolute_max_size: self.absolute_max,
            warning_blocks: self.warning_blocks,
            warning_time: self.warning_time,
        }
    }

    /// Saved form with the vanilla world border settings.
    pub fn to_nbt(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("center_x".into(), Tag::Double(self.center_x));
        c.insert("center_z".into(), Tag::Double(self.center_z));
        c.insert(
            "damage_per_block".into(),
            Tag::Double(self.damage_per_block),
        );
        c.insert("safe_zone".into(), Tag::Double(self.safe_zone));
        c.insert("warning_blocks".into(), Tag::Int(self.warning_blocks));
        c.insert("warning_time".into(), Tag::Int(self.warning_time));
        c.insert("size".into(), Tag::Double(self.size()));
        c.insert("lerp_time".into(), Tag::Long(self.lerp_time()));
        c.insert("lerp_target".into(), Tag::Double(self.lerp_target()));
        c
    }

    /// Loads the saved form without sending packets.
    pub fn load_nbt(&mut self, c: &Compound) {
        let d = |k: &str, def: f64| match c.get(k) {
            Some(Tag::Double(v)) => *v,
            Some(Tag::Float(v)) => *v as f64,
            Some(t) => t.as_i64().map_or(def, |v| v as f64),
            None => def,
        };
        self.center_x = d("center_x", 0.0);
        self.center_z = d("center_z", 0.0);
        self.damage_per_block = d("damage_per_block", 0.2);
        self.safe_zone = d("safe_zone", 5.0);
        self.warning_blocks = d("warning_blocks", 5.0) as i32;
        self.warning_time = d("warning_time", 300.0) as i32;
        let size = d("size", MAX_SIZE);
        let lerp = c.get("lerp_time").and_then(Tag::as_i64).unwrap_or(0);
        self.extent = if lerp > 0 {
            Extent::Moving {
                from: size,
                to: d("lerp_target", size),
                duration: lerp as f64,
                progress: lerp,
                size,
                previous: size,
            }
        } else {
            Extent::Fixed(size)
        };
        self.dirty = false;
        self.out = Outbox::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lerps_over_ticks() {
        let mut b = WorldBorder::default();
        b.set_size(100.0);
        b.lerp_size(100.0, 200.0, 4);
        assert_eq!(b.status(), Status::Growing);
        b.tick();
        assert_eq!(b.size(), 125.0);
        for _ in 0..3 {
            b.tick();
        }
        assert_eq!(b.size(), 200.0);
        assert_eq!(b.status(), Status::Stationary);
        assert_eq!(b.out.all.len(), 2);
    }

    #[test]
    fn damage_outside_border() {
        let mut b = WorldBorder::default();
        b.set_size(100.0);
        assert!(b.damage_at(0.0, 0.0, 0.6).is_none());
        assert!(b.damage_at(52.0, 0.0, 0.6).is_none());
        let d = b.damage_at(60.0, 0.0, 0.6).unwrap();
        assert_eq!(d, 1.0);
        b.damage_per_block = 2.0;
        assert_eq!(b.damage_at(60.0, 0.0, 0.6), Some(10.0));
    }

    #[test]
    fn save_roundtrip() {
        let mut b = WorldBorder::default();
        b.set_size(500.0);
        b.set_center(10.0, -5.0);
        let c = b.to_nbt();
        let mut o = WorldBorder::default();
        o.load_nbt(&c);
        assert_eq!(o.size(), 500.0);
        assert_eq!(o.center_x, 10.0);
        assert!(o.within(0.0, 0.0, 0.0));
    }
}
