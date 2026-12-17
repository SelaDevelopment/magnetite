// The phases of the fight against the ender dragon and the ways it flies.

use super::dragon::{DragonView, HEAD, Prey, breath_cloud, facing, harm};
use crate::entity::{Effect, Entity, GameOp};
use crate::fresh::{self, Fresh};
use crate::math::{Vec3, mth};
use crate::mob_hooks;
use crate::physics::BlockView;
use magnetite_data::entity_data::ender_dragon;
use magnetite_protocol::types::MetaValue;
use std::f32::consts::{FRAC_PI_4, FRAC_PI_8, PI};

/// Squared distance at which the dragon has reached a point.
const NEAR: f64 = 100.0;
/// Squared distance at which the dragon gives up on a point.
const LOST: f64 = 22500.0;
/// Squared distance at which the dragon spits at a player.
const SPIT_RANGE: f64 = 4096.0;
/// The level event of a dragon that spits.
const SPIT_EVENT: i32 = 1017;
/// How many points the dragon flies between.
const NODES: usize = 24;
/// The first node of the inner rings.
const INNER: usize = 12;
/// Which nodes lead to which other ones as bits.
const LINKS: [u32; NODES] = [
    6146, 8197, 8202, 16404, 32808, 32848, 65696, 131392, 131712, 263424, 526848, 525313, 1581057,
    3166214, 2138120, 6373424, 4358208, 12910976, 9044480, 9706496, 15216640, 13688832, 11763712,
    8257536,
];

/// Asks plugins about the phases a new dragon starts with. None when one removed it.
pub fn first_phases(mut e: Fresh, dim: u8) -> Option<Fresh> {
    if !e.is_dragon() || !mob_hooks::dragon_phase_listening() {
        return Some(e);
    }
    let wanted = e.d().phase;
    e.enter_phase(Phase::Hover);
    let hover = Phase::Hover as i32;
    let (mut e, first) = fresh::show(Some(dim), e, |new| mob_hooks::first_phase(new, hover))?;
    e.enter_phase(Phase::of(first).unwrap_or(Phase::Hover));
    if wanted == Phase::Hover {
        return Some(e);
    }
    let old = e.d().phase as i32;
    let (mut e, next) = fresh::show(Some(dim), e, |new| {
        mob_hooks::new_phase(new, old, wanted as i32)
    })?;
    if let Some(next) = next {
        e.enter_phase(Phase::of(next).unwrap_or(wanted));
    }
    Some(e)
}

/// Phases of the fight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Circles the island.
    Hold = 0,
    /// Flies at a player and spits a fireball.
    Strafe = 1,
    /// Flies toward the podium.
    LandingApproach = 2,
    /// Descends onto the podium.
    Landing = 3,
    /// Leaves the podium.
    Takeoff = 4,
    /// Breathes on the podium.
    Flaming = 5,
    /// Looks for players on the podium.
    Scanning = 6,
    /// Roars on the podium.
    Attacking = 7,
    /// Charges at a player.
    Charging = 8,
    /// Flies home to die.
    Dying = 9,
    /// Stays in place.
    Hover = 10,
}

impl Phase {
    /// The phase with a network id.
    pub fn of(id: i32) -> Option<Self> {
        use Phase::*;
        [
            Hold,
            Strafe,
            LandingApproach,
            Landing,
            Takeoff,
            Flaming,
            Scanning,
            Attacking,
            Charging,
            Dying,
            Hover,
        ]
        .into_iter()
        .find(|p| *p as i32 == id)
    }

    /// True for the phases on the podium.
    pub(super) fn perches(self) -> bool {
        matches!(self, Phase::Flaming | Phase::Scanning | Phase::Attacking)
    }

    /// True while the dragon does not fly around.
    pub fn sits(self) -> bool {
        self.perches() || self == Phase::Hover
    }

    /// Steepest climb of the flight.
    pub(super) fn fly_speed(self) -> f32 {
        match self {
            Phase::Charging | Phase::Dying => 3.0,
            Phase::Landing => 1.5,
            Phase::Hover => 1.0,
            _ => 0.6,
        }
    }

    /// How fast the dragon turns at a velocity.
    pub(super) fn turn_speed(self, vel: Vec3) -> f32 {
        let speed = vel.horizontal_distance_sqr().sqrt() as f32 + 1.0;
        let most = speed.min(40.0);
        if self == Phase::Landing {
            most / speed
        } else {
            0.7 / most / speed
        }
    }
}

/// Points the dragon flies along.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    points: Vec<[i32; 3]>,
    at: usize,
}

impl Route {
    fn done(&self) -> bool {
        self.at >= self.points.len()
    }
}

fn gap(a: [i32; 3], b: [i32; 3]) -> f32 {
    let d: [f32; 3] = std::array::from_fn(|i| (b[i] - a[i]) as f32);
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

/// The node nearest to a point among the nodes from a first one on.
pub(super) fn nearest_node(nodes: &[[i32; 3]; NODES], from: usize, at: Vec3) -> usize {
    let here = at.to_array().map(mth::floor);
    let (mut best, mut least) = (0, 10000.0f32);
    for (i, node) in nodes.iter().enumerate().skip(from) {
        let d = gap(*node, here);
        if d < least {
            (best, least) = (i, d);
        }
    }
    best
}

/// The shortest way between two nodes that may end at a point of its own.
pub(super) fn find_route(
    nodes: &[[i32; 3]; NODES],
    least: usize,
    (from, to): (usize, usize),
    last: Option<[i32; 3]>,
) -> Option<Route> {
    let far = |a: usize, b: usize| gap(nodes[a], nodes[b]).sqrt();
    let mut came: [Option<usize>; NODES] = [None; NODES];
    let mut cost = [0.0f32; NODES];
    let mut guess = [0.0f32; NODES];
    let mut closed = [false; NODES];
    let mut open = vec![from];
    guess[from] = far(from, to);
    let way = |came: &[Option<usize>; NODES], end: usize| {
        let mut points = vec![nodes[end]];
        let mut at = end;
        while let Some(before) = came[at] {
            points.push(nodes[before]);
            at = before;
        }
        points.reverse();
        points.extend(last);
        Route { points, at: 0 }
    };
    let mut closest = from;
    while let Some(i) = (0..open.len()).min_by(|&a, &b| guess[open[a]].total_cmp(&guess[open[b]])) {
        let here = open.swap_remove(i);
        if nodes[here] == nodes[to] {
            return Some(way(&came, here));
        }
        if far(here, to) < far(closest, to) {
            closest = here;
        }
        closed[here] = true;
        for next in least..NODES {
            if LINKS[here] & 1 << next == 0 || closed[next] {
                continue;
            }
            let score = cost[here] + far(here, next);
            let waits = open.contains(&next);
            if waits && score >= cost[next] {
                continue;
            }
            came[next] = Some(here);
            cost[next] = score;
            guess[next] = score + far(next, to);
            if !waits {
                open.push(next);
            }
        }
    }
    (closest != from).then(|| way(&came, closest))
}

// Where the dragon flies around the podium.
fn make_nodes(height: &dyn Fn(i32, i32, bool) -> i32) -> [[i32; 3]; NODES] {
    std::array::from_fn(|i| {
        let (radius, step, n, above) = match i {
            0..12 => (60.0f32, 0.2617994f32, i, 5),
            12..20 => (40.0, FRAC_PI_8, i - 12, 15),
            _ => (20.0, FRAC_PI_4, i - 20, 5),
        };
        let angle = f64::from(2.0 * (-PI + step * n as f32));
        let x = mth::floor(f64::from(radius * mth::cos(angle)));
        let z = mth::floor(f64::from(radius * mth::sin(angle)));
        [x, 73.max(height(x, z, false) + above), z]
    })
}

fn bottom(at: [i32; 3]) -> Vec3 {
    Vec3::new(
        f64::from(at[0]) + 0.5,
        f64::from(at[1]),
        f64::from(at[2]) + 0.5,
    )
}

fn middle(at: [i32; 3]) -> Vec3 {
    bottom(at) + Vec3::new(0.0, 0.5, 0.0)
}

fn corner(at: [i32; 3]) -> Vec3 {
    Vec3::new(f64::from(at[0]), f64::from(at[1]), f64::from(at[2]))
}

// How far above a player the dragon aims.
fn above(from: Vec3, to: Vec3) -> f64 {
    let flat = (to - from).horizontal_distance_sqr().sqrt();
    (0.4000000059604645 + flat / 80.0 - 1.0).min(10.0)
}

fn crystals<B: BlockView>(view: &DragonView<'_, B>) -> i32 {
    view.fight.map_or(0, |f| f.crystals)
}

// The outer nodes only count while crystals are left.
fn first_node<B: BlockView>(view: &DragonView<'_, B>) -> usize {
    if crystals(view) == 0 { INNER } else { 0 }
}

// Wraps a node number into the outer or the inner ring.
fn ring(node: i32, outer: bool) -> usize {
    if outer {
        node.rem_euclid(INNER as i32) as usize
    } else {
        ((node - INNER as i32) & 7) as usize + INNER
    }
}

impl<P> Entity<P> {
    /// Switches the dragon to a phase.
    pub fn set_phase(&mut self, phase: Phase) {
        let old = self.d().phase;
        if old == phase {
            return;
        }
        let Some(to) = mob_hooks::dragon_phase(self, old as i32, phase as i32) else {
            return;
        };
        self.enter_phase(Phase::of(to).unwrap_or(phase));
    }

    /// Starts a phase from its beginning.
    pub fn enter_phase(&mut self, phase: Phase) {
        let d = self.d();
        if d.phase != phase {
            d.snuffed.extend(d.cloud.take());
            d.phase = phase;
            d.left = d.goal.take();
            d.route = None;
            d.prey = None;
            d.timer = 0;
            d.fresh = true;
            if phase == Phase::Flaming {
                d.flames += 1;
            }
        }
        self.meta
            .set(ender_dragon::DATA_PHASE.index, MetaValue::Int(phase as i32));
    }

    /// Runs the phase and returns where it wants to fly.
    pub(super) fn phase_tick<B: BlockView>(
        &mut self,
        view: &DragonView<'_, B>,
        fx: &mut Vec<Effect>,
    ) -> Option<Vec3> {
        let ran = self.d().phase;
        match ran {
            Phase::Hold => {
                if self.dragon_arrived() {
                    self.circle(view);
                }
            }
            Phase::Strafe => self.strafe_tick(view, fx),
            Phase::LandingApproach => {
                if self.dragon_arrived() {
                    self.approach(view);
                }
            }
            Phase::Landing => self.land(view),
            Phase::Takeoff => self.take_off(view),
            Phase::Flaming => self.flame(view, fx),
            Phase::Scanning => self.scan(view),
            Phase::Attacking => {
                let d = self.d();
                d.timer += 1;
                if d.timer > 40 {
                    self.set_phase(Phase::Flaming);
                }
            }
            Phase::Charging => self.charge(),
            Phase::Dying => self.fly_home(view),
            Phase::Hover => {
                let here = self.pos;
                self.d().goal.get_or_insert(here);
            }
        }
        let d = self.d();
        if d.phase == ran { d.goal } else { d.left }
    }

    // True when the dragon needs its next point.
    fn dragon_arrived(&mut self) -> bool {
        let pos = self.pos;
        let far = self.d().goal.map_or(0.0, |g| g.distance_sqr(pos));
        !(NEAR..=LOST).contains(&far)
    }

    // The block above the podium.
    fn podium_top<B: BlockView>(&mut self, view: &DragonView<'_, B>, leaves: bool) -> [i32; 3] {
        let [x, _, z] = self.d().podium();
        [x, (view.height)(x, z, leaves), z]
    }

    fn dragon_nodes<B: BlockView>(&mut self, view: &DragonView<'_, B>) -> [[i32; 3]; NODES] {
        **self
            .d()
            .nodes
            .get_or_insert_with(|| Box::new(make_nodes(view.height)))
    }

    fn route_done(&mut self) -> bool {
        self.d().route.as_ref().is_none_or(Route::done)
    }

    // Flies to the next point of the way at a random height above it.
    fn next_leg(&mut self) {
        let Some(r) = self.d().route.as_mut().filter(|r| !r.done()) else {
            return;
        };
        let at = r.points[r.at];
        r.at += 1;
        let up = f64::from(self.rng.next_float() * 20.0);
        self.d().goal = Some(corner(at) + Vec3::new(0.0, up, 0.0));
    }

    // Starts a way between two nodes and skips the node it starts at.
    fn set_out<B: BlockView>(
        &mut self,
        view: &DragonView<'_, B>,
        way: (usize, usize),
        last: Option<[i32; 3]>,
    ) {
        let nodes = self.dragon_nodes(view);
        let mut route = find_route(&nodes, first_node(view), way, last);
        if let Some(r) = &mut route {
            r.at += 1;
        }
        self.d().route = route;
    }

    fn node_near<B: BlockView>(&mut self, view: &DragonView<'_, B>, at: Vec3) -> usize {
        let nodes = self.dragon_nodes(view);
        nearest_node(&nodes, first_node(view), at)
    }

    // Goes on around the ring of an own turn and sometimes turns back.
    fn circle_on<B: BlockView>(&mut self, view: &DragonView<'_, B>, turn: usize, outer: bool) {
        let from = self.node_near(view, self.pos);
        let mut to = from as i32;
        if self.rng.next_int(8) == 0 {
            let d = self.d();
            d.clockwise[turn] = !d.clockwise[turn];
            to += 6;
        }
        to += if self.d().clockwise[turn] { 1 } else { -1 };
        self.set_out(view, (from, ring(to, outer)), None);
    }

    // The nearest player to a point the dragon may go for.
    fn prey_near<B: BlockView>(
        &self,
        view: &DragonView<'_, B>,
        at: Vec3,
        test: impl Fn(&Prey) -> bool,
    ) -> Option<Prey> {
        view.players
            .iter()
            .filter(|p| p.enemy && test(p))
            .min_by(|a, b| a.pos.distance_sqr(at).total_cmp(&b.pos.distance_sqr(at)))
            .copied()
    }

    // True for a player in range and in sight.
    fn spots<B: BlockView>(&self, view: &DragonView<'_, B>, p: &Prey, range: f64) -> bool {
        let range = (range * p.visible).max(2.0);
        p.pos.distance_sqr(self.pos) <= range * range && self.looks_at(view, p)
    }

    fn looks_at<B: BlockView>(&self, view: &DragonView<'_, B>, p: &Prey) -> bool {
        let from = self.pos + Vec3::new(0.0, self.eye_height(), 0.0);
        let to = p.pos + Vec3::new(0.0, f64::from(p.size.eye), 0.0);
        from.distance_sqr(to) <= 128.0 * 128.0 && self.clip(view.blocks, from, to).is_none()
    }

    // The angle between the flight and a point. Half a degree is never missing.
    fn angle_to(&self, at: Vec3) -> f32 {
        let aim = Vec3::new(at.x - self.pos.x, 0.0, at.z - self.pos.z).normalize();
        let dot = facing(self.yaw, 0.0).dot(aim) as f32;
        f64::from(dot).acos().to_degrees() as f32 + 0.5
    }

    fn circle<B: BlockView>(&mut self, view: &DragonView<'_, B>) {
        if self.d().route.as_ref().is_some_and(Route::done) {
            let egg = self.podium_top(view, false);
            let left = crystals(view);
            if self.rng.next_int(left + 3) == 0 {
                self.set_phase(Phase::LandingApproach);
                return;
            }
            let near = self.prey_near(view, corner(egg), |_| true);
            if let Some(p) = near {
                let far = middle(egg).distance_sqr(p.pos) / 512.0;
                if self.rng.next_int((far + 2.0) as i32) == 0 || self.rng.next_int(left + 2) == 0 {
                    self.strafe(view, &p);
                    return;
                }
            }
        }
        if self.route_done() {
            self.circle_on(view, 0, view.fight.is_some());
        }
        self.next_leg();
    }

    /// Goes after a player.
    pub(super) fn strafe<B: BlockView>(&mut self, view: &DragonView<'_, B>, p: &Prey) {
        self.set_phase(Phase::Strafe);
        if self.d().phase != Phase::Strafe {
            return;
        }
        self.d().prey = Some((p.id, p.pos));
        let way = (self.node_near(view, self.pos), self.node_near(view, p.pos));
        let end = p.pos.to_array().map(mth::floor);
        let up = above(
            self.pos,
            Vec3::new(f64::from(end[0]), 0.0, f64::from(end[2])),
        );
        let last = [end[0], mth::floor(p.pos.y + up), end[2]];
        self.set_out(view, way, Some(last));
        self.next_leg();
    }

    fn strafe_tick<B: BlockView>(&mut self, view: &DragonView<'_, B>, fx: &mut Vec<Effect>) {
        let Some((id, last)) = self.d().prey else {
            self.set_phase(Phase::Hold);
            return;
        };
        let seen = view.players.iter().find(|p| p.id == id).copied();
        let at = seen.map_or(last, |p| p.pos);
        self.d().prey = Some((id, at));
        let pos = self.pos;
        if self.d().route.as_ref().is_some_and(Route::done) {
            self.d().goal = Some(at + Vec3::new(0.0, above(pos, at), 0.0));
        }
        if self.dragon_arrived() {
            if self.route_done() {
                self.circle_on(view, 1, crystals(view) > 0);
            }
            self.next_leg();
        }
        let seen = seen.filter(|p| at.distance_sqr(pos) < SPIT_RANGE && self.looks_at(view, p));
        let Some(p) = seen else {
            let d = self.d();
            d.timer = (d.timer - 1).max(0);
            return;
        };
        self.d().timer += 1;
        if self.d().timer >= 5 && self.angle_to(at) < 10.0 {
            self.spit(&p, fx);
            let d = self.d();
            d.timer = 0;
            if let Some(r) = &mut d.route {
                r.at = r.points.len();
            }
            self.set_phase(Phase::Hold);
        }
    }

    // Shoots a fireball from the mouth at a player.
    fn spit(&mut self, p: &Prey, fx: &mut Vec<Effect>) {
        let pos = self.pos;
        let head = self.d().parts().map_or(pos, |at| at[HEAD]);
        let look = mth::view_vector(self.head_yaw, self.pitch);
        let from = Vec3::new(head.x - look.x, head.y + 1.0, head.z - look.z);
        let to = p.pos + Vec3::new(0.0, f64::from(p.size.height) * 0.5, 0.0);
        if !self.is_silent() {
            fx.push(Effect::Game(GameOp::LevelEvent {
                event: SPIT_EVENT,
                pos: self.pos.to_array().map(mth::floor),
                data: 0,
            }));
        }
        let mut ball = crate::thing::new_fireball(
            0,
            "minecraft:dragon_fireball",
            from,
            to - from,
            Some(self.id),
            false,
            crate::entity::entity_rng(),
        );
        ball.yaw = 0.0;
        ball.pitch = 0.0;
        if let Some(ball) = mob_hooks::dragon_breath(self, ball) {
            fx.push(Effect::Spawn(Box::new(ball)));
        }
    }

    fn approach<B: BlockView>(&mut self, view: &DragonView<'_, B>) {
        if self.route_done() {
            let from = self.node_near(view, self.pos);
            let egg = self.podium_top(view, false);
            let aim = match self.prey_near(view, corner(egg), |_| true) {
                Some(p) => {
                    let way = Vec3::new(p.pos.x, 0.0, p.pos.z).normalize();
                    Vec3::new(-way.x * 40.0, 105.0, -way.z * 40.0)
                }
                None => Vec3::new(40.0, f64::from(egg[1]), 0.0),
            };
            let to = self.node_near(view, aim);
            self.set_out(view, (from, to), Some(egg));
        }
        self.next_leg();
        if self.d().route.as_ref().is_some_and(Route::done) {
            self.set_phase(Phase::Landing);
        }
    }

    fn land<B: BlockView>(&mut self, view: &DragonView<'_, B>) {
        let goal = match self.d().goal {
            Some(g) => g,
            None => bottom(self.podium_top(view, false)),
        };
        self.d().goal = Some(goal);
        if goal.distance_sqr(self.pos) < 1.0 {
            self.d().flames = 0;
            self.set_phase(Phase::Scanning);
        }
    }

    fn take_off<B: BlockView>(&mut self, view: &DragonView<'_, B>) {
        if !self.d().fresh && self.d().route.is_some() {
            let egg = self.podium_top(view, false);
            if middle(egg).distance_sqr(self.pos) >= NEAR {
                self.set_phase(Phase::Hold);
            }
            return;
        }
        self.d().fresh = false;
        let from = self.node_near(view, self.pos);
        let egg = self.podium_top(view, false);
        let far = (middle(egg).distance_sqr(self.pos).sqrt() as f32 / 4.0).max(1.0);
        let look = mth::view_vector(self.head_yaw, -6.0 / far * 1.5 * 5.0);
        let aim = Vec3::new(-look.x * 40.0, 105.0, -look.z * 40.0);
        let to = self.node_near(view, aim) as i32;
        self.set_out(view, (from, ring(to, crystals(view) > 0)), None);
        self.next_leg();
    }

    fn charge(&mut self) {
        let pos = self.pos;
        let Some(goal) = self.d().goal else {
            self.set_phase(Phase::Hold);
            return;
        };
        let waited = self.d().timer;
        if waited > 0 {
            self.d().timer += 1;
            if waited >= 10 {
                self.set_phase(Phase::Hold);
                return;
            }
        }
        if !(NEAR..=LOST).contains(&goal.distance_sqr(pos)) {
            self.d().timer += 1;
        }
    }

    // The dragon dies once it is home.
    fn fly_home<B: BlockView>(&mut self, view: &DragonView<'_, B>) {
        let goal = match self.d().goal {
            Some(g) => g,
            None => bottom(self.podium_top(view, true)),
        };
        self.d().goal = Some(goal);
        let health = if self.dragon_arrived() { 0.0 } else { 1.0 };
        self.set_health(health);
    }

    fn scan<B: BlockView>(&mut self, view: &DragonView<'_, B>) {
        self.d().timer += 1;
        let time = self.d().timer;
        let pos = self.pos;
        let near = self.prey_near(view, pos, |p| {
            (p.pos.y - pos.y).abs() <= 10.0 && self.spots(view, p, 20.0)
        });
        if let Some(p) = near {
            if time > 25 {
                self.set_phase(Phase::Attacking);
            } else if self.angle_to(p.pos) > 10.0 {
                self.turn_to(p.pos);
            }
            return;
        }
        if time < 100 {
            return;
        }
        let far = self.prey_near(view, pos, |p| self.spots(view, p, 150.0));
        self.set_phase(Phase::Takeoff);
        if let Some(p) = far {
            self.set_phase(Phase::Charging);
            if self.d().phase == Phase::Charging {
                self.d().goal = Some(p.pos);
            }
        }
    }

    // Turns the sitting dragon toward a player.
    fn turn_to(&mut self, at: Vec3) {
        let pos = self.pos;
        let head = self.d().parts().map_or(pos, |p| p[HEAD]);
        let (dx, dz) = (at.x - head.x, at.z - head.z);
        let want = 180.0 - dx.atan2(dz).to_degrees() - f64::from(self.yaw);
        let want = mth::wrap_degrees(want as f32).clamp(-100.0, 100.0);
        let far = (dx * dx + dz * dz).sqrt() as f32 + 1.0;
        let d = self.d();
        d.turn = d.turn * 0.8 + want * (0.7 / far.min(40.0) / far);
        let turn = d.turn;
        self.yaw += turn;
    }

    fn flame<B: BlockView>(&mut self, view: &DragonView<'_, B>, fx: &mut Vec<Effect>) {
        self.d().timer += 1;
        let (time, flames) = (self.d().timer, self.d().flames);
        if time >= 200 {
            self.set_phase(if flames >= 4 {
                Phase::Takeoff
            } else {
                Phase::Scanning
            });
            return;
        }
        if time != 10 {
            return;
        }
        let pos = self.pos;
        let head = self.d().parts().map_or(pos, |p| p[HEAD]);
        let look = Vec3::new(head.x - pos.x, 0.0, head.z - pos.z).normalize();
        let (x, z) = (head.x + look.x * 2.5, head.z + look.z * 2.5);
        let start = head.y + 0.5;
        let (bx, bz) = (mth::floor(x), mth::floor(z));
        let mut y = start;
        while magnetite_data::blocks::is_air_state(view.blocks.block(bx, mth::floor(y), bz)) {
            y -= 1.0;
            if y < 0.0 {
                y = start;
                break;
            }
        }
        let at = Vec3::new(x, f64::from(mth::floor(y) + 1), z);
        let owner = Some(self.id);
        let cloud = harm(0, 1).and_then(|h| breath_cloud(at, (5.0, 5.0), 200, h, owner));
        let Some(cloud) = cloud.and_then(|c| mob_hooks::dragon_breath(self, c)) else {
            return;
        };
        self.d().cloud = Some(cloud.uuid);
        fx.push(Effect::Spawn(Box::new(cloud)));
    }

    /// A crystal of the fight broke. The breaker or the nearest player is chased.
    pub fn crystal_broke<B: BlockView>(&mut self, view: &DragonView<'_, B>, by: Option<&Prey>) {
        if self.d().phase == Phase::Hold
            && let Some(p) = by.filter(|p| p.enemy)
        {
            self.strafe(view, p);
        }
    }
}
