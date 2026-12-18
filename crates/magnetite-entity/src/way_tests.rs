use super::{Leg, Way};
use crate::math::{Aabb, Vec3};
use crate::size::Size;

fn small() -> Size {
    Size {
        width: 0.25,
        height: 0.25,
        ..Size::default()
    }
}

fn seen(way: &Way) -> Vec<[i32; 3]> {
    let mut out = Vec::new();
    way.cells(|c, _| out.push(c));
    out
}

#[test]
fn a_body_at_rest_touches_the_cells_it_fills() {
    let at = Vec3::new(0.9, 1.0, 0.5);
    let cells = seen(&Way::straight(at, at, small()));
    assert_eq!(cells, [[0, 1, 0], [1, 1, 0]]);
}

#[test]
fn a_fast_body_touches_every_cell_on_its_way_once() {
    let from = Vec3::new(0.5, 1.5, 0.5);
    let way = Way::straight(from, from + Vec3::new(4.0, 0.0, 0.0), small());
    let cells = seen(&way);
    assert_eq!(cells, [0, 1, 2, 3, 4].map(|x| [x, 1, 0]));
    // Back and down at once.
    let way = Way::straight(from, from + Vec3::new(-2.0, -1.5, 0.0), small());
    let mut cells = seen(&way);
    assert_eq!(cells.first(), Some(&[0, 1, 0]));
    assert_eq!(cells.last(), Some(&[-2, 0, 0]));
    let all = cells.len();
    cells.sort_unstable();
    cells.dedup();
    assert_eq!(cells.len(), all);
    // It never comes near the corner above its end.
    assert!(!cells.contains(&[-2, 1, 0]));
}

#[test]
fn a_walk_goes_round_a_corner_and_not_through_it() {
    let from = Vec3::new(0.5, 1.0, 0.5);
    let mut way = Way::straight(from, Vec3::new(1.5, 1.0, 1.4), small());
    way.wish = way.to - way.from;
    let cells = seen(&way);
    assert!(cells.contains(&[1, 1, 0]) && !cells.contains(&[0, 1, 1]));
    way.to = Vec3::new(1.4, 1.0, 1.5);
    way.wish = way.to - way.from;
    let cells = seen(&way);
    assert!(cells.contains(&[0, 1, 1]) && !cells.contains(&[1, 1, 0]));
}

#[test]
fn a_very_long_way_skips_to_its_end() {
    let from = Vec3::new(0.5, 1.5, 0.5);
    let way = Way::straight(from, from + Vec3::new(50.0, 0.0, 0.0), small());
    let cells = seen(&way);
    assert!(cells.contains(&[16, 1, 0]) && !cells.contains(&[17, 1, 0]));
    assert_eq!(cells.last(), Some(&[50, 1, 0]));
}

#[test]
fn a_way_meets_a_flat_box_it_jumps_over_in_one_tick() {
    let from = Vec3::new(0.5, 3.0, 0.5);
    let leg = Leg {
        from,
        to: Vec3::new(0.5, 0.0, 0.5),
    };
    let way = Way::straight(leg.from, leg.to, small());
    let flat = Aabb::new(Vec3::new(0.0, 1.0, 0.0), Vec3::new(1.0, 1.1, 1.0));
    assert!(way.meets(&leg, &flat));
    assert!(!way.meets(&leg, &flat.move_by(Vec3::new(2.0, 0.0, 0.0))));
    assert!(way.passes(&leg, [0, 1, 0]) && !way.passes(&leg, [1, 1, 0]));
}
