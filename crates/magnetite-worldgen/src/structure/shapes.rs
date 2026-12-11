// Neighbour shape updates run after templates without a known shape.

use super::geom::Direction;
use super::level::Level;
use super::place::block_tag;
use super::states;

fn is_stairs(s: u32) -> bool {
    block_tag("stairs").contains(states::block_name(s))
}

fn facing(s: u32) -> Option<Direction> {
    Direction::from_name(states::get(s, "facing")?)
}

fn step(p: (i32, i32, i32), d: Direction) -> (i32, i32, i32) {
    (p.0 + d.step_x(), p.1 + d.step_y(), p.2 + d.step_z())
}

fn can_take_shape(
    level: &Level<'_, '_>,
    state: u32,
    pos: (i32, i32, i32),
    face: Direction,
) -> bool {
    let n = step(pos, face);
    let ns = level.get(n.0, n.1, n.2);
    !is_stairs(ns)
        || facing(ns) != facing(state)
        || states::get(ns, "half") != states::get(state, "half")
}

fn stairs_shape(level: &Level<'_, '_>, state: u32, pos: (i32, i32, i32)) -> &'static str {
    let Some(f) = facing(state) else {
        return "straight";
    };
    let half = states::get(state, "half");
    let front = step(pos, f);
    let fs = level.get(front.0, front.1, front.2);
    if is_stairs(fs)
        && states::get(fs, "half") == half
        && let Some(rf) = facing(fs)
        && rf.is_z_axis() != f.is_z_axis()
        && can_take_shape(level, state, pos, rf.opposite())
    {
        return if rf == f.counter_clockwise() {
            "outer_left"
        } else {
            "outer_right"
        };
    }
    let back = step(pos, f.opposite());
    let bs = level.get(back.0, back.1, back.2);
    if is_stairs(bs)
        && states::get(bs, "half") == half
        && let Some(rf) = facing(bs)
        && rf.is_z_axis() != f.is_z_axis()
        && can_take_shape(level, state, pos, rf)
    {
        return if rf == f.counter_clockwise() {
            "inner_left"
        } else {
            "inner_right"
        };
    }
    "straight"
}

fn is_exception(s: u32) -> bool {
    let n = states::block_name(s);
    n.ends_with("shulker_box")
        || matches!(
            n,
            "minecraft:barrier"
                | "minecraft:jack_o_lantern"
                | "minecraft:carved_pumpkin"
                | "minecraft:melon"
                | "minecraft:pumpkin"
        )
        || block_tag("leaves").contains(n)
}

// True when the face of the neighbour toward the block is a full square.
fn sturdy(neighbour: u32, toward: Direction) -> bool {
    let boxes = magnetite_data::blocks::collision_boxes(neighbour);
    use Direction as D;
    for i in 0..16 {
        for j in 0..16 {
            let (u, v) = ((f64::from(i) + 0.5) / 16.0, (f64::from(j) + 0.5) / 16.0);
            let hit = boxes.iter().any(|b| {
                let (lo, hi, a, c) = match toward {
                    D::Up | D::Down => (b[1], b[4], (b[0], b[3]), (b[2], b[5])),
                    D::North | D::South => (b[2], b[5], (b[0], b[3]), (b[1], b[4])),
                    _ => (b[0], b[3], (b[2], b[5]), (b[1], b[4])),
                };
                let high = matches!(toward, D::Up | D::South | D::East);
                (if high { hi >= 1.0 } else { lo <= 0.0 })
                    && u >= a.0
                    && u <= a.1
                    && v >= c.0
                    && v <= c.1
            });
            if !hit {
                return false;
            }
        }
    }
    true
}

fn connects_fence(me: u32, n: u32, d: Direction) -> bool {
    let nn = states::block_name(n);
    let fences = block_tag("fences");
    let same = fences.contains(nn)
        && (nn == "minecraft:nether_brick_fence")
            == (states::block_name(me) == "minecraft:nether_brick_fence");
    if same {
        return true;
    }
    if block_tag("fence_gates").contains(nn)
        && let Some(f) = facing(n)
    {
        return f.is_z_axis() != d.opposite().is_z_axis();
    }
    !is_exception(n) && sturdy(n, d.opposite())
}

fn connects_pane(n: u32, d: Direction) -> bool {
    let nn = states::block_name(n);
    if nn == "minecraft:iron_bars" || nn.ends_with("glass_pane") || block_tag("walls").contains(nn)
    {
        return true;
    }
    !is_exception(n) && sturdy(n, d.opposite())
}

// True when the bottom face of the block covers a footprint in sixteenths.
fn covers(above: u32, rect: [i32; 4]) -> bool {
    let boxes = magnetite_data::blocks::collision_boxes(above);
    for i in rect[0]..rect[2] {
        for j in rect[1]..rect[3] {
            let (u, v) = ((f64::from(i) + 0.5) / 16.0, (f64::from(j) + 0.5) / 16.0);
            if !boxes
                .iter()
                .any(|b| b[1] <= 0.0 && u >= b[0] && u <= b[3] && v >= b[2] && v <= b[5])
            {
                return false;
            }
        }
    }
    true
}

fn wall_side(connected: bool, above: u32, d: Direction) -> &'static str {
    use Direction as D;
    if !connected {
        return "none";
    }
    let rect = match d {
        D::North => [7, 0, 9, 9],
        D::South => [7, 7, 9, 16],
        D::East => [7, 7, 16, 9],
        _ => [0, 7, 9, 9],
    };
    if covers(above, rect) { "tall" } else { "low" }
}

fn connects_wall(n: u32, d: Direction) -> bool {
    let nn = states::block_name(n);
    if block_tag("walls").contains(nn) || nn == "minecraft:iron_bars" || nn.ends_with("glass_pane")
    {
        return true;
    }
    if block_tag("fence_gates").contains(nn) {
        return facing(n).is_some_and(|f| f.is_z_axis() != d.opposite().is_z_axis());
    }
    !is_exception(n) && sturdy(n, d.opposite())
}

fn wall_update(level: &Level<'_, '_>, state: u32, pos: (i32, i32, i32), d: Direction) -> u32 {
    use Direction as D;
    let conn = |dir: D| states::get(state, dir.name()).is_some_and(|v| v != "none");
    let n = step(pos, if d == D::Up { d } else { D::Up });
    let above = level.get(n.0, n.1, n.2);
    let mut c = [conn(D::North), conn(D::East), conn(D::South), conn(D::West)];
    if d != D::Up {
        let np = step(pos, d);
        let n = level.get(np.0, np.1, np.2);
        let i = [D::North, D::East, D::South, D::West]
            .iter()
            .position(|x| *x == d)
            .unwrap_or(0);
        c[i] = connects_wall(n, d);
    }
    let mut out = state;
    for (i, dir) in [D::North, D::East, D::South, D::West].iter().enumerate() {
        out = states::set(out, dir.name(), wall_side(c[i], above, *dir));
    }
    let side = |dir: D| states::get(out, dir.name()).unwrap_or("none");
    let post_top = block_tag("walls").contains(states::block_name(above))
        && states::get(above, "up") == Some("true");
    let (n, e, s, w) = (side(D::North), side(D::East), side(D::South), side(D::West));
    let (nn, en, sn, wn) = (n == "none", e == "none", s == "none", w == "none");
    let corner = (nn && sn && wn && en) || nn != sn || wn != en;
    let up = if post_top || corner {
        true
    } else if (n == "tall" && s == "tall") || (e == "tall" && w == "tall") {
        false
    } else {
        block_tag("wall_post_override").contains(states::block_name(above))
            || covers(above, [7, 7, 9, 9])
    };
    states::set(out, "up", if up { "true" } else { "false" })
}

fn door_update(level: &Level<'_, '_>, state: u32, pos: (i32, i32, i32), d: Direction) -> u32 {
    let lower = states::get(state, "half") == Some("lower");
    if matches!(d, Direction::Up | Direction::Down) && lower == (d == Direction::Up) {
        let n = step(pos, d);
        let ns = level.get(n.0, n.1, n.2);
        if states::block_name(ns) == states::block_name(state)
            && states::get(ns, "half") != states::get(state, "half")
        {
            return states::set(ns, "half", if lower { "lower" } else { "upper" });
        }
        return 0;
    }
    state
}

// Wall mounted blocks that vanish without support.
fn survives_on_wall(level: &Level<'_, '_>, name: &str, pos: (i32, i32, i32), f: Direction) -> bool {
    let sup = step(pos, f.opposite());
    let s = level.get(sup.0, sup.1, sup.2);
    if name.ends_with("_wall_banner") {
        magnetite_data::blocks::is_solid(s)
    } else if name.ends_with("wall_torch") || name == "minecraft:ladder" {
        sturdy(s, f)
    } else {
        true
    }
}

fn connected(state: u32) -> Option<Direction> {
    let f = facing(state)?;
    Some(if states::get(state, "type") == Some("left") {
        f.clockwise()
    } else {
        f.counter_clockwise()
    })
}

// Chests join or leave a double chest when a neighbour changes.
fn chest_update(state: u32, neighbour: u32, d: Direction) -> u32 {
    if states::block_name(neighbour) == states::block_name(state) {
        let nt = states::get(neighbour, "type").unwrap_or("single");
        if states::get(state, "type") == Some("single")
            && nt != "single"
            && facing(state) == facing(neighbour)
            && connected(neighbour) == Some(d.opposite())
        {
            let opposite = if nt == "left" { "right" } else { "left" };
            return states::set(state, "type", opposite);
        }
    } else if connected(state) == Some(d) {
        return states::set(state, "type", "single");
    }
    state
}

/// Shape update of one state for a change at a neighbouring position.
pub fn update_shape(level: &Level<'_, '_>, state: u32, pos: (i32, i32, i32), d: Direction) -> u32 {
    let name = states::block_name(state);
    if block_tag("doors").contains(name) {
        return door_update(level, state, pos, d);
    }
    if block_tag("walls").contains(name) {
        return if d == Direction::Down {
            state
        } else {
            wall_update(level, state, pos, d)
        };
    }
    if let Some(f) = facing(state)
        && d == f.opposite()
        && !survives_on_wall(level, name, pos, f)
    {
        return 0;
    }
    if !d.is_horizontal() {
        return state;
    }
    if is_stairs(state) {
        return states::set(state, "shape", stairs_shape(level, state, pos));
    }
    let np = step(pos, d);
    let n = level.get(np.0, np.1, np.2);
    if name == "minecraft:chest" || name == "minecraft:trapped_chest" {
        return chest_update(state, n, d);
    }
    if block_tag("fences").contains(name) {
        let v = if connects_fence(state, n, d) {
            "true"
        } else {
            "false"
        };
        return states::set(state, d.name(), v);
    }
    if name == "minecraft:iron_bars" || name.ends_with("glass_pane") {
        let v = if connects_pane(n, d) { "true" } else { "false" };
        return states::set(state, d.name(), v);
    }
    state
}

/// Updates the shapes of placed blocks and of the blocks around the placed area.
pub fn update_after_placement(level: &mut Level<'_, '_>, placed: &[(i32, i32, i32)]) {
    let set: std::collections::HashSet<(i32, i32, i32)> = placed.iter().copied().collect();
    for &p in placed {
        for d in Direction::ALL {
            let n = step(p, d);
            if set.contains(&n) {
                continue;
            }
            let s = level.get(p.0, p.1, p.2);
            let ns = update_shape(level, s, p, d);
            if ns != s {
                level.update_state(p.0, p.1, p.2, ns);
            }
            let nb = level.get(n.0, n.1, n.2);
            let nn = update_shape(level, nb, n, d.opposite());
            if nn != nb {
                level.update_state(n.0, n.1, n.2, nn);
            }
        }
    }
    let order = [
        Direction::West,
        Direction::East,
        Direction::North,
        Direction::South,
        Direction::Down,
        Direction::Up,
    ];
    for &p in placed {
        let mut s = level.get(p.0, p.1, p.2);
        let old = s;
        for d in order {
            s = update_shape(level, s, p, d);
        }
        if s != old {
            level.update_state(p.0, p.1, p.2, s);
        }
    }
}
