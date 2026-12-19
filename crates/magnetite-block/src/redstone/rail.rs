// Rails, powered rails and detector rails.

use super::{face_rigid, has_neighbor_signal};
use crate::behaviour::{Behaviour, PlaceContext, behaviour};
use crate::level::{Dir, EntityRef, Level, Pos, offset};
use crate::state::{self, block_id, default_of};
use crate::update::{
    drop_resources, neighbor_changed_with, remove_block, set_block, update_neighbors_at,
    update_neighbour_for_output_signal,
};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    Powered,
    Detector,
}

struct Rail {
    kind: Kind,
}

static PLAIN: Rail = Rail { kind: Kind::Plain };
static POWERED: Rail = Rail {
    kind: Kind::Powered,
};
static DETECTOR: Rail = Rail {
    kind: Kind::Detector,
};

pub(super) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    match name {
        "rail" => Some(&PLAIN),
        "powered_rail" | "activator_rail" => Some(&POWERED),
        "detector_rail" => Some(&DETECTOR),
        _ => None,
    }
}

pub(crate) fn is_rail(s: u32) -> bool {
    matches!(
        state::name(s),
        "minecraft:rail"
            | "minecraft:powered_rail"
            | "minecraft:detector_rail"
            | "minecraft:activator_rail"
    )
}

fn is_rail_at(level: &dyn Level, pos: Pos) -> bool {
    is_rail(level.block(pos))
}

fn shape_of(s: u32) -> &'static str {
    state::prop(s, "shape").unwrap_or("north_south")
}

fn is_slope(shape: &str) -> bool {
    shape.starts_with("ascending")
}

fn up(p: Pos) -> Pos {
    offset(p, Dir::Up)
}

fn connections_of(shape: &str, pos: Pos) -> Vec<Pos> {
    let n = offset(pos, Dir::North);
    let s = offset(pos, Dir::South);
    let w = offset(pos, Dir::West);
    let e = offset(pos, Dir::East);
    match shape {
        "north_south" => vec![n, s],
        "east_west" => vec![w, e],
        "ascending_east" => vec![w, up(e)],
        "ascending_west" => vec![up(w), e],
        "ascending_north" => vec![up(n), s],
        "ascending_south" => vec![n, up(s)],
        "south_east" => vec![e, s],
        "south_west" => vec![w, s],
        "north_west" => vec![w, n],
        _ => vec![e, n],
    }
}

fn static_shape(s: &str) -> &'static str {
    match s {
        "east_west" => "east_west",
        "ascending_east" => "ascending_east",
        "ascending_west" => "ascending_west",
        "ascending_north" => "ascending_north",
        "ascending_south" => "ascending_south",
        "south_east" => "south_east",
        "south_west" => "south_west",
        "north_west" => "north_west",
        "north_east" => "north_east",
        _ => "north_south",
    }
}

struct RailState {
    pos: Pos,
    state: u32,
    straight: bool,
    connections: Vec<Pos>,
}

impl RailState {
    fn new(pos: Pos, state: u32) -> Self {
        Self {
            pos,
            state,
            straight: !state::is(state, "minecraft:rail"),
            connections: connections_of(shape_of(state), pos),
        }
    }

    fn get_rail(level: &dyn Level, pos: Pos) -> Option<RailState> {
        for p in [pos, up(pos), offset(pos, Dir::Down)] {
            let s = level.block(p);
            if is_rail(s) {
                return Some(RailState::new(p, s));
            }
        }
        None
    }

    fn has_rail(level: &dyn Level, pos: Pos) -> bool {
        is_rail_at(level, pos)
            || is_rail_at(level, up(pos))
            || is_rail_at(level, offset(pos, Dir::Down))
    }

    fn has_connection(&self, p: Pos) -> bool {
        self.connections
            .iter()
            .any(|c| c[0] == p[0] && c[2] == p[2])
    }

    fn connects_to(&self, other: &RailState) -> bool {
        self.has_connection(other.pos)
    }

    fn remove_soft_connections(&mut self, level: &dyn Level) {
        let mut i = 0;
        while i < self.connections.len() {
            match Self::get_rail(level, self.connections[i]) {
                Some(r) if r.connects_to(self) => {
                    self.connections[i] = r.pos;
                    i += 1;
                }
                _ => {
                    self.connections.remove(i);
                }
            }
        }
    }

    fn count_potential_connections(&self, level: &dyn Level) -> i32 {
        Dir::PLANE
            .iter()
            .filter(|&&d| Self::has_rail(level, offset(self.pos, d)))
            .count() as i32
    }

    fn can_connect_to(&self, other: &RailState) -> bool {
        self.connects_to(other) || self.connections.len() != 2
    }

    fn connect_to(&mut self, level: &mut dyn Level, other: &RailState) {
        self.connections.push(other.pos);
        let north = offset(self.pos, Dir::North);
        let south = offset(self.pos, Dir::South);
        let west = offset(self.pos, Dir::West);
        let east = offset(self.pos, Dir::East);
        let n = self.has_connection(north);
        let s = self.has_connection(south);
        let w = self.has_connection(west);
        let e = self.has_connection(east);
        let mut shape: Option<&str> = None;
        if n || s {
            shape = Some("north_south");
        }
        if w || e {
            shape = Some("east_west");
        }
        if !self.straight {
            if s && e && !n && !w {
                shape = Some("south_east");
            }
            if s && w && !n && !e {
                shape = Some("south_west");
            }
            if n && w && !s && !e {
                shape = Some("north_west");
            }
            if n && e && !s && !w {
                shape = Some("north_east");
            }
        }
        if shape == Some("north_south") {
            if is_rail_at(level, up(north)) {
                shape = Some("ascending_north");
            }
            if is_rail_at(level, up(south)) {
                shape = Some("ascending_south");
            }
        }
        if shape == Some("east_west") {
            if is_rail_at(level, up(east)) {
                shape = Some("ascending_east");
            }
            if is_rail_at(level, up(west)) {
                shape = Some("ascending_west");
            }
        }
        self.state = state::with(self.state, "shape", shape.unwrap_or("north_south"));
        set_block(level, self.pos, self.state, 3);
    }

    fn has_neighbor_rail(level: &dyn Level, me: &RailState, pos: Pos) -> bool {
        match Self::get_rail(level, pos) {
            None => false,
            Some(mut n) => {
                n.remove_soft_connections(level);
                n.can_connect_to(me)
            }
        }
    }

    fn place(
        &mut self,
        level: &mut dyn Level,
        has_signal: bool,
        first: bool,
        default_shape: &'static str,
    ) {
        let north = offset(self.pos, Dir::North);
        let south = offset(self.pos, Dir::South);
        let west = offset(self.pos, Dir::West);
        let east = offset(self.pos, Dir::East);
        let n = Self::has_neighbor_rail(level, self, north);
        let s = Self::has_neighbor_rail(level, self, south);
        let w = Self::has_neighbor_rail(level, self, west);
        let e = Self::has_neighbor_rail(level, self, east);
        let mut shape: Option<&'static str> = None;
        let ns = n || s;
        let we = w || e;
        if ns && !we {
            shape = Some("north_south");
        }
        if we && !ns {
            shape = Some("east_west");
        }
        let se = s && e;
        let sw = s && w;
        let ne = n && e;
        let nw = n && w;
        if !self.straight {
            if se && !n && !w {
                shape = Some("south_east");
            }
            if sw && !n && !e {
                shape = Some("south_west");
            }
            if nw && !s && !e {
                shape = Some("north_west");
            }
            if ne && !s && !w {
                shape = Some("north_east");
            }
        }
        if shape.is_none() {
            if ns && we {
                shape = Some(default_shape);
            } else if ns {
                shape = Some("north_south");
            } else if we {
                shape = Some("east_west");
            }
            if !self.straight {
                if has_signal {
                    if se {
                        shape = Some("south_east");
                    }
                    if sw {
                        shape = Some("south_west");
                    }
                    if ne {
                        shape = Some("north_east");
                    }
                    if nw {
                        shape = Some("north_west");
                    }
                } else {
                    if nw {
                        shape = Some("north_west");
                    }
                    if ne {
                        shape = Some("north_east");
                    }
                    if sw {
                        shape = Some("south_west");
                    }
                    if se {
                        shape = Some("south_east");
                    }
                }
            }
        }
        if shape == Some("north_south") {
            if is_rail_at(level, up(north)) {
                shape = Some("ascending_north");
            }
            if is_rail_at(level, up(south)) {
                shape = Some("ascending_south");
            }
        }
        if shape == Some("east_west") {
            if is_rail_at(level, up(east)) {
                shape = Some("ascending_east");
            }
            if is_rail_at(level, up(west)) {
                shape = Some("ascending_west");
            }
        }
        let shape = shape.unwrap_or(default_shape);
        self.connections = connections_of(shape, self.pos);
        self.state = state::with(self.state, "shape", shape);
        if first || level.block(self.pos) != self.state {
            set_block(level, self.pos, self.state, 3);
            for i in 0..self.connections.len() {
                if let Some(mut nb) = Self::get_rail(level, self.connections[i]) {
                    nb.remove_soft_connections(level);
                    if nb.can_connect_to(self) {
                        nb.connect_to(level, self);
                    }
                }
            }
        }
    }
}

fn update_dir(level: &mut dyn Level, pos: Pos, s: u32, first: bool) -> u32 {
    let current = static_shape(shape_of(s));
    let signal = has_neighbor_signal(level, pos);
    let mut rs = RailState::new(pos, s);
    rs.place(level, signal, first, current);
    rs.state
}

fn find_powered_signal(level: &dyn Level, pos: Pos, s: u32, forward: bool, depth: i32) -> bool {
    if depth >= 8 {
        return false;
    }
    let (mut x, mut y, mut z) = (pos[0], pos[1], pos[2]);
    let mut check_below = true;
    let mut shape = shape_of(s);
    match shape {
        "north_south" => z += if forward { 1 } else { -1 },
        "east_west" => x += if forward { -1 } else { 1 },
        "ascending_east" => {
            if forward {
                x -= 1;
            } else {
                x += 1;
                y += 1;
                check_below = false;
            }
            shape = "east_west";
        }
        "ascending_west" => {
            if forward {
                x -= 1;
                y += 1;
                check_below = false;
            } else {
                x += 1;
            }
            shape = "east_west";
        }
        "ascending_north" => {
            if forward {
                z += 1;
            } else {
                z -= 1;
                y += 1;
                check_below = false;
            }
            shape = "north_south";
        }
        "ascending_south" => {
            if forward {
                z += 1;
                y += 1;
                check_below = false;
            } else {
                z -= 1;
            }
            shape = "north_south";
        }
        _ => {}
    }
    if same_rail_with_power(level, [x, y, z], s, forward, depth, shape) {
        return true;
    }
    check_below && same_rail_with_power(level, [x, y - 1, z], s, forward, depth, shape)
}

fn same_rail_with_power(
    level: &dyn Level,
    pos: Pos,
    me: u32,
    forward: bool,
    depth: i32,
    dir: &str,
) -> bool {
    let s = level.block(pos);
    if block_id(s) != block_id(me) {
        return false;
    }
    let my = shape_of(s);
    if dir == "east_west" && matches!(my, "north_south" | "ascending_north" | "ascending_south") {
        return false;
    }
    if dir == "north_south" && matches!(my, "east_west" | "ascending_east" | "ascending_west") {
        return false;
    }
    if !state::flag(s, "powered") {
        return false;
    }
    has_neighbor_signal(level, pos) || find_powered_signal(level, pos, s, forward, depth + 1)
}

fn can_support_rigid(level: &dyn Level, pos: Pos) -> bool {
    face_rigid(level, pos, Dir::Up)
}

fn should_be_removed(level: &dyn Level, pos: Pos, shape: &str) -> bool {
    if !can_support_rigid(level, offset(pos, Dir::Down)) {
        return true;
    }
    match shape {
        "ascending_east" => !can_support_rigid(level, offset(pos, Dir::East)),
        "ascending_west" => !can_support_rigid(level, offset(pos, Dir::West)),
        "ascending_north" => !can_support_rigid(level, offset(pos, Dir::North)),
        "ascending_south" => !can_support_rigid(level, offset(pos, Dir::South)),
        _ => false,
    }
}

fn source_is_signal(source: u32) -> bool {
    let Some(name) = magnetite_data::registries::BLOCK.name(source) else {
        return false;
    };
    let d = default_of(name);
    behaviour(d).is_signal_source(d)
}

// Part of a detector rail where carts count.
fn cart_box(pos: Pos) -> [[f64; 3]; 2] {
    let p = pos.map(f64::from);
    [
        [p[0] + 0.2, p[1], p[2] + 0.2],
        [p[0] + 0.8, p[1] + 0.8, p[2] + 0.8],
    ]
}

fn carts_inside(level: &dyn Level, pos: Pos) -> Vec<EntityRef> {
    let [min, max] = cart_box(pos);
    let mut all = level.entities_in_box(min, max);
    all.retain(|e| e.kind.ends_with("minecart"));
    all
}

/// Rolls the loot of the carts a comparator reads on a detector rail.
pub(crate) fn unpack_carts(level: &mut dyn Level, pos: Pos) {
    for cart in carts_inside(level, pos) {
        level.unpack_container_entity(cart.id);
    }
}

// Comparators read command block carts first and then carts with a container.
fn cart_signal(level: &dyn Level, pos: Pos) -> i32 {
    let carts = carts_inside(level, pos);
    let command = carts
        .iter()
        .find(|e| e.kind == "minecraft:command_block_minecart");
    if let Some(cart) = command {
        return level.cart_success(cart.id);
    }
    let [min, max] = cart_box(pos);
    level
        .container_entities_in_box(min, max)
        .iter()
        .find(|(id, _)| carts.iter().any(|c| c.id == *id))
        .map_or(0, |(_, items)| super::container::signal_of(items))
}

impl Rail {
    fn update_state(&self, level: &mut dyn Level, s: u32, pos: Pos, source: u32) {
        match self.kind {
            Kind::Plain => {
                if source_is_signal(source)
                    && RailState::new(pos, s).count_potential_connections(level) == 3
                {
                    update_dir(level, pos, s, false);
                }
            }
            Kind::Powered => {
                let powered = state::flag(s, "powered");
                let should = has_neighbor_signal(level, pos)
                    || find_powered_signal(level, pos, s, true, 0)
                    || find_powered_signal(level, pos, s, false, 0);
                if should != powered && crate::plugin::switches_fully(pos, should) {
                    set_block(level, pos, state::with_flag(s, "powered", should), 3);
                    let id = block_id(s);
                    update_neighbors_at(level, offset(pos, Dir::Down), id);
                    if is_slope(shape_of(s)) {
                        update_neighbors_at(level, up(pos), id);
                    }
                }
            }
            Kind::Detector => {}
        }
    }

    fn update_state_full(&self, level: &mut dyn Level, s: u32, pos: Pos, moved: bool) -> u32 {
        let new = update_dir(level, pos, s, true);
        if self.kind != Kind::Plain {
            neighbor_changed_with(level, new, pos, block_id(s), moved);
        }
        new
    }

    fn check_pressed(&self, level: &mut dyn Level, pos: Pos, s: u32) {
        if !self.can_survive(level, s, pos) || block_id(level.block(pos)) != block_id(s) {
            return;
        }
        let was = state::flag(s, "powered");
        let mut should = !carts_inside(level, pos).is_empty();
        if should != was && !crate::plugin::switches(pos, should) {
            should = was;
        }
        let id = block_id(s);
        if should != was {
            let new = state::with_flag(s, "powered", should);
            set_block(level, pos, new, 3);
            self.power_connected(level, pos, new);
            update_neighbors_at(level, pos, id);
            update_neighbors_at(level, offset(pos, Dir::Down), id);
        }
        if should {
            level.schedule_tick(pos, id, 20, 0);
        }
        update_neighbour_for_output_signal(level, pos, id);
    }

    fn power_connected(&self, level: &mut dyn Level, pos: Pos, s: u32) {
        let rs = RailState::new(pos, s);
        for c in rs.connections {
            let cs = level.block(c);
            neighbor_changed_with(level, cs, c, block_id(cs), false);
        }
    }
}

impl Behaviour for Rail {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let ew = matches!(ctx.horizontal_facing(), Dir::East | Dir::West);
        let water = magnetite_data::blocks::fluid(level.block(ctx.pos))
            == magnetite_data::blocks::Fluid::Water;
        Some(state::with_flag(
            state::with(
                default,
                "shape",
                if ew { "east_west" } else { "north_south" },
            ),
            "waterlogged",
            water,
        ))
    }

    fn can_survive(&self, level: &dyn Level, _s: u32, pos: Pos) -> bool {
        can_support_rigid(level, offset(pos, Dir::Down))
    }

    fn on_place(&self, level: &mut dyn Level, s: u32, pos: Pos, old: u32, moved: bool) {
        if block_id(old) != block_id(s) {
            let new = self.update_state_full(level, s, pos, moved);
            if self.kind == Kind::Detector {
                self.check_pressed(level, pos, new);
            }
        }
    }

    fn neighbor_changed(&self, level: &mut dyn Level, s: u32, pos: Pos, source: u32, moved: bool) {
        if block_id(level.block(pos)) != block_id(s) {
            return;
        }
        if should_be_removed(level, pos, shape_of(s)) {
            drop_resources(level, s, pos);
            remove_block(level, pos, moved);
        } else {
            self.update_state(level, s, pos, source);
        }
    }

    fn affect_neighbors_after_removal(&self, level: &mut dyn Level, s: u32, pos: Pos, moved: bool) {
        if moved {
            return;
        }
        let id = block_id(s);
        if is_slope(shape_of(s)) {
            update_neighbors_at(level, up(pos), id);
        }
        if self.kind != Kind::Plain {
            update_neighbors_at(level, pos, id);
            update_neighbors_at(level, offset(pos, Dir::Down), id);
        }
    }

    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        if self.kind == Kind::Detector && state::flag(s, "powered") {
            self.check_pressed(level, pos, s);
        }
    }

    fn is_entity_sensitive(&self, _s: u32) -> bool {
        self.kind == Kind::Detector
    }

    fn entity_inside(&self, level: &mut dyn Level, s: u32, pos: Pos, _e: &EntityRef) {
        if self.kind == Kind::Detector && !state::flag(s, "powered") {
            self.check_pressed(level, pos, s);
        }
    }

    fn is_signal_source(&self, _s: u32) -> bool {
        self.kind == Kind::Detector
    }

    fn signal(&self, _level: &dyn Level, s: u32, _pos: Pos, _dir: Dir) -> i32 {
        if self.kind == Kind::Detector && state::flag(s, "powered") {
            15
        } else {
            0
        }
    }

    fn direct_signal(&self, _level: &dyn Level, s: u32, _pos: Pos, dir: Dir) -> i32 {
        if self.kind == Kind::Detector && state::flag(s, "powered") && dir == Dir::Up {
            15
        } else {
            0
        }
    }

    fn analog_output(&self, level: &dyn Level, s: u32, pos: Pos) -> Option<i32> {
        if self.kind != Kind::Detector {
            return None;
        }
        let powered = state::flag(s, "powered");
        Some(if powered { cart_signal(level, pos) } else { 0 })
    }
}
