use crate::entity::Entity;
use crate::math::{Aabb, Axis, Vec3, mth};
use crate::physics::clip_entering;
use crate::size::Size;

/// Block borders a move crosses before only its end counts.
const CROSSINGS: usize = 16;
/// How much smaller the box is that touches blocks.
const SLACK: f64 = 1.0e-5;
const AXES: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

/// One straight part of a move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Leg {
    pub from: Vec3,
    pub to: Vec3,
}

/// The way a body took through the blocks in one tick.
#[derive(Debug, Clone, Copy)]
pub struct Way {
    from: Vec3,
    to: Vec3,
    size: Size,
    wish: Vec3,
}

impl Way {
    /// A straight way from one place to another.
    pub fn straight(from: Vec3, to: Vec3, size: Size) -> Self {
        let wish = Vec3::ZERO;
        Self {
            from,
            to,
            size,
            wish,
        }
    }

    // The block columns a body at a place takes up.
    fn span(&self, at: Vec3) -> ([i32; 3], [i32; 3]) {
        let b = Aabb::of_entity(at, self.size.width, self.size.height).deflate(SLACK);
        (
            AXES.map(|a| mth::floor(b.min(a))),
            AXES.map(|a| mth::floor(b.max(a))),
        )
    }

    // A body that walks moves up or down first and then along the longer side.
    fn legs(&self) -> ([Leg; 3], usize) {
        let d = self.to - self.from;
        let whole = Leg {
            from: self.from,
            to: self.to,
        };
        let mut legs = [whole; 3];
        if self.wish == Vec3::ZERO || d == Vec3::ZERO {
            return (legs, 1);
        }
        let order = if self.wish.x.abs() < self.wish.z.abs() {
            [Axis::Y, Axis::Z, Axis::X]
        } else {
            [Axis::Y, Axis::X, Axis::Z]
        };
        let (mut at, mut n) = (self.from, 0);
        for a in order.into_iter().filter(|&a| d.axis(a) != 0.0) {
            let to = at.with_axis(a, at.axis(a) + d.axis(a));
            legs[n] = Leg { from: at, to };
            (at, n) = (to, n + 1);
        }
        (legs, n)
    }

    /// Shows every block cell the body touches in the order it reaches them. A cell may come twice.
    pub fn cells(&self, mut see: impl FnMut([i32; 3], &Leg)) {
        let end = self.span(self.to);
        let whole = Leg {
            from: self.from,
            to: self.to,
        };
        if self.span(self.from) == end {
            each(end, |c| see(c, &whole));
            return;
        }
        let (legs, n) = self.legs();
        let mut left = CROSSINGS;
        for leg in &legs[..n] {
            each(self.span(leg.from), |c| see(c, leg));
            if !self.cross(leg, &mut left, &mut see) {
                let stay = Leg {
                    from: self.to,
                    to: self.to,
                };
                each(end, |c| see(c, &stay));
                return;
            }
        }
    }

    // Shows the cells a leg reaches after its start. False when it crossed too many borders.
    fn cross(&self, leg: &Leg, left: &mut usize, see: &mut impl FnMut([i32; 3], &Leg)) -> bool {
        let d = leg.to - leg.from;
        let b = Aabb::of_entity(leg.from, self.size.width, self.size.height).deflate(SLACK);
        let (low, high) = self.span(leg.from);
        let goal = self.span(leg.to);
        let ahead = |i: usize| d.axis(AXES[i]) > 0.0;
        let front =
            |(low, high): ([i32; 3], [i32; 3]), i: usize| if ahead(i) { high[i] } else { low[i] };
        let mut lead: [i32; 3] = std::array::from_fn(|i| front((low, high), i));
        loop {
            // The border the box reaches next.
            let mut next: Option<(f64, usize)> = None;
            for (i, &a) in AXES.iter().enumerate() {
                if lead[i] == front(goal, i) {
                    continue;
                }
                let (edge, border) = if ahead(i) {
                    (b.max(a), lead[i] + 1)
                } else {
                    (b.min(a), lead[i])
                };
                let t = (f64::from(border) - edge) / d.axis(a);
                if next.is_none_or(|(soon, _)| t < soon) {
                    next = Some((t, i));
                }
            }
            let Some((t, i)) = next else {
                return true;
            };
            if *left == 0 {
                return false;
            }
            *left -= 1;
            lead[i] += if ahead(i) { 1 } else { -1 };
            let (mut low, mut high) = self.span(leg.from + d * t.clamp(0.0, 1.0));
            for o in 0..3 {
                if ahead(o) {
                    (low[o], high[o]) = (low[o].min(lead[o]), lead[o]);
                } else {
                    (low[o], high[o]) = (lead[o], high[o].max(lead[o]));
                }
            }
            (low[i], high[i]) = (lead[i], lead[i]);
            each((low, high), |c| see(c, leg));
        }
    }

    /// Whether the body meets a box on one part of its way.
    pub fn meets(&self, leg: &Leg, b: &Aabb) -> bool {
        let half = f64::from(self.size.width) / 2.0 - 1.0e-7;
        let tall = f64::from(self.size.height) / 2.0;
        let room = b.inflate(half, tall - 1.0e-7, half);
        let middle = Vec3::new(0.0, tall, 0.0);
        let (from, to) = (leg.from + middle, leg.to + middle);
        holds(&room, from) || holds(&room, to) || clip_entering(from, to, &room).is_some()
    }

    /// Whether the feet pass through a block cell on one part of the way.
    pub fn passes(&self, leg: &Leg, cell: [i32; 3]) -> bool {
        let low = Vec3::from_array(cell.map(f64::from));
        let b = Aabb::new(low, low + Vec3::new(1.0, 1.0, 1.0));
        holds(&b, leg.from) || clip_entering(leg.from, leg.to, &b).is_some()
    }
}

impl<P> Entity<P> {
    /// Forgets the way that led here.
    pub fn start_way(&mut self) {
        self.old_pos = self.pos;
        self.wish = Vec3::ZERO;
    }

    /// The way of this tick.
    pub fn way(&self) -> Way {
        Way {
            from: self.old_pos,
            to: self.pos,
            size: self.size(),
            wish: self.wish,
        }
    }
}

fn holds(b: &Aabb, p: Vec3) -> bool {
    AXES.iter()
        .all(|&a| b.min(a) <= p.axis(a) && p.axis(a) < b.max(a))
}

fn each((low, high): ([i32; 3], [i32; 3]), mut see: impl FnMut([i32; 3])) {
    for x in low[0]..=high[0] {
        for y in low[1]..=high[1] {
            for z in low[2]..=high[2] {
                see([x, y, z]);
            }
        }
    }
}

#[cfg(test)]
#[path = "way_tests.rs"]
mod way_tests;
