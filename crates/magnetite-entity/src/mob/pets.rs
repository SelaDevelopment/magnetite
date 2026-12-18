// Tamed animals that follow and beg and the way cats attack.

use super::nav;
use super::path::{self, PathKind};
use super::targets::living;
use crate::entity::{Effect, Entity, GameOp, Level, NearPlayer};
use crate::gameevent::containing;
use crate::math::{Aabb, Vec3, mth};
use crate::physics::BlockView;
use magnetite_data::{blocks, entity_data as ed};
use magnetite_protocol::types::MetaValue;

/// Squared distance from which a pet jumps to its owner at once.
const TOO_FAR: f64 = 144.0;
/// How far away a wolf notices food in a hand.
const BEG_RANGE: f64 = 8.0;
/// Ticks between two bites of a cat.
const BITE_EVERY: i32 = 20;

// Goal ticks are halved because goals update every other tick.
use super::goals::reduced;

/// What pets do besides fighting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PetGoal {
    /// Stays where its owner told it to sit.
    Sit,
    /// Walks after its owner.
    Follow {
        /// Distance it starts at.
        from: f64,
        /// Distance it stops at.
        to: f64,
        delay: i32,
    },
    /// Looks at a player with food in hand.
    Beg { player: i32, time: i32 },
    /// Sneaks up on its prey and bites it.
    Stalk { target: i32, wait: i32 },
}

impl PetGoal {
    pub(crate) fn follow(from: f64, to: f64) -> Self {
        PetGoal::Follow { from, to, delay: 0 }
    }

    pub(crate) fn beg() -> Self {
        PetGoal::Beg {
            player: -1,
            time: 0,
        }
    }

    pub(crate) fn stalk() -> Self {
        PetGoal::Stalk {
            target: -1,
            wait: 0,
        }
    }

    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            PetGoal::Sit => "sit_when_ordered_to",
            PetGoal::Follow { .. } => "follow_owner",
            PetGoal::Beg { .. } => "wolf_beg",
            PetGoal::Stalk { .. } => "ocelot_attack",
        }
    }

    /// The vanilla class name.
    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            PetGoal::Sit => "SitWhenOrderedToGoal",
            PetGoal::Follow { .. } => "FollowOwnerGoal",
            PetGoal::Beg { .. } => "BegGoal",
            PetGoal::Stalk { .. } => "OcelotAttackGoal",
        }
    }
}

impl<P> Entity<P> {
    // The owner while the pet may walk to them.
    fn owner_to_follow(&mut self, level: &impl Level) -> Option<NearPlayer> {
        let m = self.m();
        let id = m.x.owner.filter(|_| !m.x.sitting)?;
        if self.vehicle.is_some() || self.leash.is_some() || level.spectator(id) {
            return None;
        }
        // An owner far away is only known by place.
        living(level, id).or_else(|| {
            let (pos, _) = level.place_of(id)?;
            (pos.distance_sqr(self.pos) >= TOO_FAR).then_some(NearPlayer {
                id,
                pos,
                eye_height: 0.0,
                attackable: false,
            })
        })
    }

    /// A pet far from its owner jumps to them.
    pub(super) fn catch_up_with_owner(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if let Some(o) = self.owner_to_follow(level)
            && self.pos.distance_sqr(o.pos) >= TOO_FAR
        {
            fx.push(Effect::Game(GameOp::JoinOwner(self.id)));
        }
    }

    /// Ten tries for a free spot around the owner of a pet.
    pub fn join_owner(&mut self, level: &impl BlockView, to: Vec3) {
        let at = containing(to.to_array());
        for _ in 0..10 {
            let dx = self.rng.next_int(7) - 3;
            let dz = self.rng.next_int(7) - 3;
            if dx.abs() < 2 && dz.abs() < 2 {
                continue;
            }
            let dy = self.rng.next_int(3) - 1;
            let p = [at[0] + dx, at[1] + dy, at[2] + dz];
            if self.has_room_at(level, p) && self.appear_at(p) {
                return;
            }
        }
    }

    fn has_room_at(&self, level: &impl BlockView, p: [i32; 3]) -> bool {
        let below = level.block(p[0], p[1] - 1, p[2]);
        let flies = self.kind.name == "minecraft:parrot";
        if path::kind_at(level, self.dim, p) != PathKind::Walkable
            || !flies && nav::is_leaves(below)
        {
            return false;
        }
        let shift = [0, 1, 2].map(|i| f64::from(p[i] - self.block_pos()[i]));
        let b = self.bbox().move_by(Vec3::new(shift[0], shift[1], shift[2]));
        let cells = |lo: f64, hi: f64| mth::floor(lo)..=mth::floor(hi - 1.0e-7);
        cells(b.min.x, b.max.x).all(|x| {
            cells(b.min.y - 1.0, b.max.y).all(|y| {
                cells(b.min.z, b.max.z).all(|z| {
                    let at = Vec3::new(f64::from(x), f64::from(y), f64::from(z));
                    blocks::collision_boxes(level.block(x, y, z))
                        .iter()
                        .all(|c| !of_shape(c).move_by(at).intersects(&b))
                })
            })
        })
    }

    fn appear_at(&mut self, p: [i32; 3]) -> bool {
        self.appear(super::random_pos::bottom_center(p))
    }

    /// Moves a pet after plugins were asked.
    pub(super) fn appear(&mut self, place: Vec3) -> bool {
        let old = self.pos;
        let look = [f64::from(self.yaw), f64::from(self.pitch)];
        let to = place.to_array();
        let Some(to) = crate::entity_events::teleport(
            crate::entity_events::Who::of(self),
            [old.x, old.y, old.z, look[0], look[1]],
            [to[0], to[1], to[2], look[0], look[1]],
        ) else {
            return false;
        };
        self.pos = Vec3::new(to[0], to[1], to[2]);
        self.start_way();
        self.needs_sync = true;
        self.m().nav.stop();
        true
    }

    fn set_begging(&mut self, on: bool) {
        self.meta
            .set(ed::wolf::DATA_INTERESTED_ID.index, MetaValue::Boolean(on));
    }
}

fn of_shape(c: &[f64; 6]) -> Aabb {
    Aabb::new(Vec3::new(c[0], c[1], c[2]), Vec3::new(c[3], c[4], c[5]))
}

// True for an item that makes a wolf beg.
fn wanted(item: i32) -> bool {
    let name = crate::item_info::item_name(item);
    name == "bone" || super::feed::is_food("wolf", name)
}

// A pet sits on order and while its owner is not in its world.
fn sits_down<P>(e: &mut Entity<P>, level: &impl Level) -> bool {
    let (ordered, owner) = (e.m().x.sitting, e.m().x.owner);
    if !ordered && !e.is_tame() || e.in_water || !e.on_ground {
        return false;
    }
    let here = |id: i32| level.player(id).is_some() || level.place_of(id).is_some();
    !owner.is_some_and(here) || ordered && !owner_in_danger(e, level)
}

// A pet does not sit down while its owner close by is hurt.
fn owner_in_danger<P>(e: &mut Entity<P>, level: &impl Level) -> bool {
    let Some(o) = e.m().x.owner.and_then(|id| level.player(id)) else {
        return false;
    };
    let now = level.tick();
    o.pos.distance_sqr(e.pos) < TOO_FAR
        && level
            .fights(o.id)
            .and_then(|f| f.hurt_by)
            .is_some_and(|(_, at)| now.saturating_sub(at) <= 100)
}

/// Vanilla canUse of a pet goal.
pub(crate) fn can_use<P>(g: &mut PetGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        PetGoal::Sit => sits_down(e, level),
        PetGoal::Follow { from, .. } => {
            let range = *from * *from;
            e.owner_to_follow(level)
                .is_some_and(|o| e.pos.distance_sqr(o.pos) >= range)
        }
        PetGoal::Beg { player, .. } => {
            let seen = level.nearest_player_where(e.pos, BEG_RANGE, &|p| {
                !level.spectator(p.id) && super::targets::sees(e, level, p)
            });
            let found = seen.filter(|p| level.holds(p.id, &wanted));
            *player = found.map_or(-1, |p| p.id);
            found.is_some()
        }
        PetGoal::Stalk { target, .. } => {
            let t = super::goals::live_target(e, level);
            *target = t.map_or(*target, |t| t.id);
            t.is_some()
        }
    }
}

/// Vanilla canContinueToUse of a pet goal.
pub(crate) fn can_continue<P>(g: &mut PetGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        PetGoal::Sit => e.m().x.sitting,
        PetGoal::Follow { to, .. } => {
            let range = *to * *to;
            !e.m().nav.is_done()
                && e.owner_to_follow(level)
                    .is_some_and(|o| e.pos.distance_sqr(o.pos) > range)
        }
        PetGoal::Beg { player, time } => {
            *time > 0
                && level.player(*player).is_some_and(|p| {
                    p.pos.distance_sqr(e.pos) <= BEG_RANGE * BEG_RANGE && level.holds(p.id, &wanted)
                })
        }
        PetGoal::Stalk { target, .. } => {
            let near = living(level, *target).is_some_and(|t| t.pos.distance_sqr(e.pos) <= 225.0);
            near && (!e.m().nav.is_done() || can_use(g, e, level))
        }
    }
}

/// Vanilla start of a pet goal.
pub(crate) fn start<P>(g: &mut PetGoal, e: &mut Entity<P>, level: &impl Level) {
    match g {
        PetGoal::Sit => {
            e.m().nav.stop();
            e.sit_pose(true);
        }
        PetGoal::Follow { delay, .. } => {
            *delay = 0;
            e.m().nav.set_cost(PathKind::Water, Some(0.0));
            // The path is there before the next check asks for it.
            if let Some(o) = e.owner_to_follow(level) {
                nav::chase(e, level, &o, 1.0);
            }
        }
        PetGoal::Beg { time, .. } => {
            *time = reduced(40 + e.rng.next_int(40));
            e.set_begging(true);
        }
        PetGoal::Stalk { .. } => {}
    }
}

/// Vanilla stop of a pet goal.
pub(crate) fn stop<P>(g: &mut PetGoal, e: &mut Entity<P>) {
    match g {
        PetGoal::Sit => e.sit_pose(false),
        PetGoal::Follow { .. } => {
            e.m().nav.stop();
            e.m().nav.set_cost(PathKind::Water, None);
        }
        PetGoal::Stalk { .. } => e.m().nav.stop(),
        PetGoal::Beg { .. } => e.set_begging(false),
    }
}

/// Vanilla tick of a pet goal.
pub(crate) fn tick<P>(
    g: &mut PetGoal,
    e: &mut Entity<P>,
    level: &impl Level,
    fx: &mut Vec<Effect>,
) {
    let eyes = |p: &NearPlayer| Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
    match g {
        PetGoal::Sit => {}
        PetGoal::Follow { delay, .. } => {
            let Some(o) = e.owner_to_follow(level) else {
                return;
            };
            let far = e.pos.distance_sqr(o.pos) >= TOO_FAR;
            if !far {
                e.m().look.set_look_at(eyes(&o));
            }
            *delay -= 1;
            if *delay > 0 {
                return;
            }
            *delay = reduced(10);
            if far {
                fx.push(Effect::Game(GameOp::JoinOwner(e.id)));
            } else {
                nav::chase(e, level, &o, 1.0);
            }
        }
        PetGoal::Beg { player, time } => {
            if let Some(p) = level.player(*player) {
                e.m().look.set_look_at(eyes(&p));
            }
            *time -= 1;
        }
        PetGoal::Stalk { target, wait } => {
            let Some(t) = living(level, *target) else {
                return;
            };
            e.m().look.set_look_at(eyes(&t));
            let width = f64::from(e.size().width) * 2.0;
            let (near, far) = (width * width, e.pos.distance_sqr(t.pos));
            let speed = if far > near && far < 16.0 {
                1.33
            } else if far < 225.0 {
                0.6
            } else {
                0.8
            };
            nav::chase(e, level, &t, speed);
            *wait = (*wait - 1).max(0);
            if far <= near && *wait <= 0 {
                *wait = BITE_EVERY;
                let damage = e.m().x.attack;
                fx.push(Effect::Game(GameOp::Melee {
                    attacker: e.id,
                    target: t.id,
                    damage,
                }));
            }
        }
    }
}
