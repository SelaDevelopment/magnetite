// How mobs with a brain look and walk around when nothing else is on.

use super::goals::{Gaze, chosen, reduced};
use super::nav;
use super::state::mates;
use super::targets::{living, sees};
use crate::entity::{Effect, Entity, Level, NearEntity, kind_name};
use crate::entity_events::reason;
use crate::gameevent::containing;
use crate::math::Vec3;
use Pastime::*;

/// Ticks a walk takes at most.
const WALK_TIME: (i32, i32) = (150, 250);
/// Ticks a mob rests or waits for its next look.
const REST: (i32, i32) = (30, 60);
/// Ticks a mob looks at something.
const LOOK_TIME: (i32, i32) = (45, 90);
/// Ticks between two looks around.
const LOOK_AROUND: (i32, i32) = (150, 250);
/// How far a mob walks to meet another.
const MEET: f64 = 8.0;
/// How far a mob sees others.
const SIGHT: f64 = 16.0;
/// How close a mate must be for a baby.
const MATE_REACH: f64 = 3.0;
/// Nearest and farthest a baby follows a grown one from.
const FOLLOW: (f64, f64) = (5.0, 17.0);

/// What catches the eye of a mob.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Interest {
    /// Someone.
    Who(i32),
    /// A place.
    Place(Vec3),
}

/// Something a mob may do next.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Pastime {
    /// Walks to a place nearby.
    Stroll,
    /// Walks to what it looks at.
    Approach,
    /// Walks to the closest one of a type.
    Meet(&'static str),
    /// Walks home now and then.
    GoHome,
    /// Walks around its home.
    NearHome,
    /// A camel sits down or stands up.
    Sit,
    /// Does nothing.
    Rest,
}

/// How a kind of mob walks around.
#[derive(Debug)]
pub(crate) struct Pace {
    speed: f64,
    parts: &'static [(i32, Pastime)],
}

const PIGLIN: &str = "minecraft:piglin";
const BRUTE: &str = "minecraft:piglin_brute";

pub(super) static GOAT: Pace = Pace {
    speed: 1.0,
    parts: &[(2, Stroll), (2, Approach), (1, Rest)],
};
pub(super) static CAMEL: Pace = Pace {
    speed: 2.0,
    parts: &[(1, Stroll), (1, Approach), (1, Sit), (1, Rest)],
};
pub(super) static ARMADILLO: Pace = Pace {
    speed: 1.0,
    parts: &[(1, Stroll), (1, Approach), (1, Rest)],
};
pub(super) static HOGLIN: Pace = Pace {
    speed: 0.4,
    parts: &[(2, Stroll), (2, Approach), (1, Rest)],
};
pub(super) static PIGLINS: Pace = Pace {
    speed: 0.6,
    parts: &[(2, Stroll), (2, Meet(PIGLIN)), (2, Approach), (1, Rest)],
};
pub(super) static BRUTES: Pace = Pace {
    speed: 0.6,
    parts: &[
        (2, Stroll),
        (2, Meet(PIGLIN)),
        (2, Meet(BRUTE)),
        (2, GoHome),
        (2, NearHome),
        (1, Rest),
    ],
};

/// How a kind of mob looks around.
#[derive(Debug)]
pub(crate) enum Eyes {
    /// Looks at something close every now and then.
    Sometimes(Gaze, f64),
    /// Looks at one of these groups after the other.
    Always(&'static [Gaze]),
    /// Turns its head a little.
    Around,
}

/// Looks at players.
pub(super) static PLAYERS: [Eyes; 1] = [Eyes::Sometimes(Gaze::Players, 6.0)];
/// Looks at players or around.
pub(super) static CURIOUS: [Eyes; 2] = [Eyes::Sometimes(Gaze::Players, 6.0), Eyes::Around];
/// Looks at everything alive that is very close.
pub(super) static CLOSE: [Eyes; 1] = [Eyes::Sometimes(Gaze::Living, 6.0)];
/// Looks at everything alive.
pub(super) static WATCHFUL: [Eyes; 1] = [Eyes::Sometimes(Gaze::Living, 8.0)];
/// What piglins look at.
pub(super) static PIGLIN_EYES: [Eyes; 1] = [Eyes::Always(&[
    Gaze::Players,
    Gaze::Only(PIGLIN),
    Gaze::Living,
])];
/// What piglin brutes look at.
pub(super) static BRUTE_EYES: [Eyes; 1] = [Eyes::Always(&[
    Gaze::Players,
    Gaze::Only(PIGLIN),
    Gaze::Only(BRUTE),
    Gaze::Living,
])];

/// A walk to a place or to someone.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Walk {
    to: Vec3,
    who: Option<i32>,
    // Blocks it stops before its goal.
    close: i32,
}

/// What a mob does right now.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Doing {
    Nothing,
    Walking(Walk),
    Sitting,
    Resting,
}

/// Goals of mobs with a brain.
#[derive(Debug)]
pub(crate) enum IdleGoal {
    /// Walks around or rests.
    Wander {
        /// What it may do.
        pace: &'static Pace,
        doing: Doing,
        until: u64,
        /// Ticks from which it goes home or walks around its home again.
        homesick: [u64; 2],
    },
    /// Looks around.
    Look {
        /// What it looks at.
        eyes: &'static [Eyes],
        next: i32,
        rest: u64,
        turns: u64,
        left: i32,
    },
    /// Two in love walk to each other until a baby comes.
    Court {
        mate: i32,
        speed: f64,
        /// Blocks they keep between them.
        close: i32,
        due: u64,
        over: bool,
    },
    /// A baby walks after a grown one.
    Follow { walk: Walk, speed: f64, until: u64 },
}

impl IdleGoal {
    pub(super) fn court(speed: f64, close: i32) -> Self {
        Self::Court {
            mate: -1,
            speed,
            close,
            due: 0,
            over: false,
        }
    }

    pub(super) fn follow(speed: f64) -> Self {
        let walk = Walk {
            to: Vec3::ZERO,
            who: None,
            close: FOLLOW.0 as i32 - 1,
        };
        Self::Follow {
            walk,
            speed,
            until: 0,
        }
    }

    pub(super) fn wander(pace: &'static Pace) -> Self {
        Self::Wander {
            pace,
            doing: Doing::Nothing,
            until: 0,
            homesick: [0; 2],
        }
    }

    pub(super) fn look(eyes: &'static [Eyes]) -> Self {
        Self::Look {
            eyes,
            next: 0,
            rest: 0,
            turns: 0,
            left: 0,
        }
    }

    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            Self::Wander { .. } => "random_stroll",
            Self::Look { .. } => "look_at_player",
            Self::Court { .. } => "breed",
            Self::Follow { .. } => "follow_parent",
        }
    }

    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            Self::Wander { .. } => "RandomStroll",
            Self::Look { .. } => "SetEntityLookTarget",
            Self::Court { .. } => "AnimalMakeLove",
            Self::Follow { .. } => "BabyFollowAdult",
        }
    }

    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Wander {
                pace,
                doing,
                until,
                homesick,
            } => {
                if e.m().x.target.is_some() || !e.m().nav.is_done() {
                    return false;
                }
                let mut parts = pace.parts.to_vec();
                let next = loop {
                    if parts.is_empty() {
                        return false;
                    }
                    let next = e.draw_part(&mut parts);
                    if let Some(next) = e.pastime(level, next, homesick) {
                        break next;
                    }
                };
                let time = match next {
                    Doing::Nothing => return false,
                    Doing::Walking(_) => WALK_TIME,
                    Doing::Sitting | Doing::Resting => REST,
                };
                *doing = next;
                *until = level.tick() + e.rng.int_between(time.0, time.1) as u64;
                true
            }
            Self::Look {
                eyes,
                next,
                rest,
                turns,
                left,
            } => {
                let now = level.tick();
                for eye in eyes.iter() {
                    if e.m().look.interest.is_some() {
                        break;
                    }
                    let found = match eye {
                        Eyes::Sometimes(gaze, range) => e
                            .onlooker(level, *gaze, *range)
                            .filter(|_| ticks_down(next, e))
                            .map(Interest::Who),
                        Eyes::Always(groups) => e.next_look(level, groups, rest),
                        Eyes::Around if now < *turns => None,
                        Eyes::Around => {
                            let (low, high) = LOOK_AROUND;
                            *turns = now + e.rng.int_between(low, high) as u64;
                            let yaw = e.yaw + e.rng.next_float() * 60.0 - 30.0;
                            let eye = e.pos + Vec3::new(0.0, e.eye_height(), 0.0);
                            Some(Interest::Place(eye + view(yaw)))
                        }
                    };
                    e.m().look.interest = found;
                }
                *left = reduced(e.rng.int_between(LOOK_TIME.0, LOOK_TIME.1));
                e.m().look.interest.is_some()
            }
            Self::Court {
                mate, due, over, ..
            } => {
                if e.m().x.love <= 0 || e.m().x.age != 0 || e.has_egg() {
                    return false;
                }
                let (name, me) = (e.kind.name, e.id);
                let suits = |n: &NearEntity| {
                    n.id != me && n.love && n.adult && mates(name, kind_name(n.kind))
                };
                let Some(found) = e.closest_seen(level, SIGHT, suits) else {
                    return false;
                };
                (*mate, *over) = (found, false);
                *due = level.tick() + 60 + e.rng.next_int(50) as u64;
                true
            }
            Self::Follow { walk, until, .. } => {
                let stays = e.is_camel() && e.camel_refuses_to_move(level.game_time());
                if e.m().x.age >= 0 || stays || !e.m().nav.is_done() {
                    return false;
                }
                let kind = e.kind.id;
                let grown = |n: &NearEntity| n.kind == kind && n.adult;
                let found = e.closest_seen(level, SIGHT, grown);
                let Some(t) = found.and_then(|id| living(level, id)) else {
                    return false;
                };
                let (near, range) = FOLLOW;
                if !(near * near..range * range).contains(&t.pos.distance_sqr(e.pos)) {
                    return false;
                }
                let to = chosen(e, level, t.id, reason::FOLLOW_LEADER);
                let Some(t) = to.and_then(|id| living(level, id)) else {
                    return false;
                };
                (walk.to, walk.who) = (t.pos, Some(t.id));
                *until = level.tick() + e.rng.int_between(WALK_TIME.0, WALK_TIME.1) as u64;
                steps(e, walk.to) > walk.close
            }
        }
    }

    pub(crate) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Wander { doing, until, .. } => match doing {
                Doing::Nothing | Doing::Sitting => false,
                Doing::Resting => level.tick() <= *until,
                Doing::Walking(w) => {
                    let there = steps(e, w.to) <= w.close;
                    !there && !e.m().nav.is_done() && level.tick() <= *until
                }
            },
            Self::Look { left, .. } => *left > 0 && e.interesting(level).is_some(),
            Self::Court { mate, over, .. } => {
                let there = level.entity(*mate).is_some_and(|n| n.love && n.alive);
                let seen = || living(level, *mate).is_some_and(|t| sees(e, level, &t));
                !*over && e.mob().is_some_and(|m| m.x.love > 0) && there && seen()
            }
            Self::Follow { walk, until, .. } => {
                let there = steps(e, walk.to) <= walk.close;
                !there && !e.m().nav.is_done() && level.tick() <= *until
            }
        }
    }

    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            Self::Wander { pace, doing, .. } => match doing {
                Doing::Walking(w) => w.step(e, level, pace.speed),
                Doing::Sitting => e.change_camel_pose(level.game_time(), fx),
                _ => {}
            },
            Self::Follow { walk, speed, .. } => {
                e.m().look.interest = walk.who.map(Interest::Who);
                walk.step(e, level, *speed);
            }
            _ => {}
        }
    }

    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>) {
        match self {
            Self::Wander { doing, .. } => {
                if matches!(doing, Doing::Walking(_)) {
                    e.m().nav.stop();
                }
                *doing = Doing::Nothing;
            }
            Self::Look { .. } => e.m().look.interest = None,
            Self::Court { .. } | Self::Follow { .. } => e.m().nav.stop(),
        }
    }

    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            Self::Wander { pace, doing, .. } => {
                if let Doing::Walking(w) = doing {
                    w.step(e, level, pace.speed);
                }
            }
            Self::Follow { walk, speed, .. } => walk.step(e, level, *speed),
            Self::Court {
                mate,
                speed,
                close,
                due,
                over,
            } => {
                let Some(t) = living(level, *mate) else {
                    return;
                };
                let eyes = t.pos + Vec3::new(0.0, t.eye_height, 0.0);
                e.m().look.set_look_at(eyes);
                if steps(e, t.pos) > *close {
                    nav::keep_to(e, level, t.pos, None, *speed);
                } else {
                    e.m().nav.stop();
                }
                if level.tick() < *due {
                    return;
                }
                *over = true;
                // One of the two has the baby.
                let near = t.pos.distance_sqr(e.pos) < MATE_REACH * MATE_REACH;
                if near && e.id < *mate {
                    fx.push(Effect::Breed { a: e.id, b: *mate });
                }
            }
            Self::Look {
                eyes, rest, left, ..
            } => {
                *left -= 1;
                if let Some(at) = e.interesting(level) {
                    e.m().look.set_look_at(at);
                }
                // Piglins rest their eyes while they still look at someone.
                let rests = matches!(eyes, [Eyes::Always(_)]);
                if rests && level.tick() > *rest {
                    *rest = level.tick() + e.rng.int_between(REST.0, REST.1) as u64;
                }
            }
        }
    }
}

impl Walk {
    // Keeps walking to its goal wherever that is now.
    fn step<P>(&mut self, e: &mut Entity<P>, level: &impl Level, speed: f64) {
        if let Some(t) = self.who.and_then(|id| living(level, id)) {
            self.to = t.pos;
        }
        let speed = e.wet_pace(speed);
        nav::keep_to(e, level, self.to, None, speed);
    }
}

// Counts down to the next look.
fn ticks_down<P>(next: &mut i32, e: &mut Entity<P>) -> bool {
    if *next <= 0 {
        *next = reduced(e.rng.int_between(REST.0, REST.1));
        return false;
    }
    *next -= 1;
    *next == 0
}

// The direction of a level look.
fn view(yaw: f32) -> Vec3 {
    let turn = f64::from(yaw).to_radians();
    Vec3::new(-turn.sin(), 0.0, turn.cos())
}

// Blocks to a place along the axes.
fn steps<P>(e: &Entity<P>, to: Vec3) -> i32 {
    let (here, at) = (e.block_pos(), containing(to.to_array()));
    (0..3).map(|i| (here[i] - at[i]).abs()).sum()
}

impl<P> Entity<P> {
    // The closest one of a group it sees.
    fn onlooker(&self, level: &impl Level, gaze: Gaze, range: f64) -> Option<i32> {
        self.closest_seen(level, range, |n| match gaze {
            Gaze::Players => n.is_player,
            Gaze::Only(kind) => kind_name(n.kind) == kind,
            _ => true,
        })
    }

    // The closest living thing it sees that fits.
    fn closest_seen(
        &self,
        level: &impl Level,
        range: f64,
        fits: impl Fn(&NearEntity) -> bool,
    ) -> Option<i32> {
        let mut near = Vec::new();
        level.entities_near(&self.bbox().inflate(range, range, range), &mut near);
        let far = |at: Vec3| at.distance_sqr(self.pos);
        near.retain(|n| {
            let close = n.alive && n.id != self.id && far(n.pos) <= range * range;
            close && fits(n) && !(n.is_player && level.spectator(n.id))
        });
        near.sort_by(|a, b| far(a.pos).total_cmp(&far(b.pos)));
        let seen = |id: i32| living(level, id).is_some_and(|t| sees(self, level, &t));
        near.into_iter().map(|n| n.id).find(|id| seen(*id))
    }

    // Looks at one of some groups or rests its eyes.
    fn next_look(
        &mut self,
        level: &impl Level,
        groups: &'static [Gaze],
        rest: &mut u64,
    ) -> Option<Interest> {
        let now = level.tick();
        if now <= *rest {
            return None;
        }
        let mut parts: Vec<_> = groups.iter().map(|g| (1, Some(*g))).collect();
        parts.push((1, None));
        while !parts.is_empty() {
            let Some(group) = self.draw_part(&mut parts) else {
                break;
            };
            if let Some(id) = self.onlooker(level, group, 8.0) {
                return Some(Interest::Who(id));
            }
        }
        *rest = now + self.rng.int_between(REST.0, REST.1) as u64;
        None
    }

    // Where the thing it looks at is right now.
    fn interesting(&mut self, level: &impl Level) -> Option<Vec3> {
        match self.m().look.interest? {
            Interest::Place(at) => Some(at),
            Interest::Who(id) => {
                let t = living(level, id).filter(|t| sees(self, level, t))?;
                Some(t.pos + Vec3::new(0.0, t.eye_height, 0.0))
            }
        }
    }

    // Works out a pastime. None when it cannot do that.
    fn pastime(
        &mut self,
        level: &impl Level,
        next: Pastime,
        homesick: &mut [u64; 2],
    ) -> Option<Doing> {
        let now = level.tick();
        let stays = self.is_camel() && self.camel_refuses_to_move(level.game_time());
        let walk = |to: Vec3, who: Option<i32>, close: i32| Walk { to, who, close };
        let home = self.feud().and_then(|f| f.home);
        let home = home.filter(|h| h.0 == self.dim).map(|h| h.1);
        let near = |e: &Self, far: f64| {
            let middle =
                home.map(|h| Vec3::new(0.5, 0.5, 0.5) + Vec3::from_array(h.map(f64::from)));
            middle.is_some_and(|m| m.distance_sqr(e.pos) < far * far)
        };
        let found = match next {
            Stroll if stays => return None,
            Stroll => nav::random_pos(self, level, 10, 7, true).map(|p| walk(p, None, 0)),
            Approach if stays || self.envies(level) => return None,
            Approach => match self.m().look.interest? {
                Interest::Place(at) => Some(walk(at, None, 3)),
                Interest::Who(id) => living(level, id).map(|t| walk(t.pos, Some(id), 3)),
            },
            Meet(kind) => {
                let id = self.onlooker(level, Gaze::Only(kind), 16.0)?;
                let at = living(level, id)?.pos;
                if at.distance_sqr(self.pos) > MEET * MEET {
                    return Some(Doing::Nothing);
                }
                self.m().look.interest = Some(Interest::Who(id));
                Some(walk(at, Some(id), 2))
            }
            GoHome if !near(self, 100.0) => return None,
            GoHome if now <= homesick[0] => None,
            GoHome => {
                homesick[0] = now + 80;
                home.map(|h| walk(super::random_pos::bottom_center(h), None, 2))
            }
            NearHome if !near(self, 5.0) => return None,
            NearHome if now <= homesick[1] => None,
            NearHome => {
                homesick[1] = now + 180;
                nav::random_pos(self, level, 8, 6, true).map(|p| walk(p, None, 1))
            }
            Sit if !self.camel_may_change(level) => return None,
            Sit => return Some(Doing::Sitting),
            Rest => return Some(Doing::Resting),
        };
        let found = found.filter(|w| steps(self, w.to) > w.close);
        Some(found.map_or(Doing::Nothing, Doing::Walking))
    }
}

#[cfg(test)]
#[path = "idle_tests.rs"]
mod tests;
