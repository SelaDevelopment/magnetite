// Steering of mobs that fly or swim straight to the nodes of a path.

use crate::entity::Entity;
use crate::math::Vec3;

/// Heads for the next node of the path.
pub(super) fn follow<P>(e: &mut Entity<P>) {
    let pos = e.pos;
    let m = e.m();
    let Some(n) = m.nav.next_node() else {
        return;
    };
    let center = |n: [i32; 3]| {
        Vec3::new(
            f64::from(n[0]) + 0.5,
            f64::from(n[1]) + 0.1,
            f64::from(n[2]) + 0.5,
        )
    };
    let next = if (center(n) - pos).length() < 0.8 {
        m.nav.advance()
    } else {
        Some(n)
    };
    m.x.fly_to = next.map(center);
}
