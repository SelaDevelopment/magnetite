// Asks the class a plugin wrote for an entity about what it does itself.

use crate::entity::{DamageSource, Effect, Entity};
use crate::math::Vec3;
use crate::plugin_hooks::{self as hooks, Answer, Payload, ids};

/// What a plugin class answers itself. One bit each.
pub mod method {
    /// It gets hurt.
    pub const HURT: i32 = 1;
    /// It dies.
    pub const DIE: i32 = 1 << 1;
    /// It is killed like by the kill command.
    pub const KILL: i32 = 1 << 2;
    /// It leaves for good.
    pub const REMOVE: i32 = 1 << 3;
    /// A player clicks it before anything else happens.
    pub const INTERACT: i32 = 1 << 4;
    /// A player uses it.
    pub const USE: i32 = 1 << 5;
    /// A player touches it.
    pub const TOUCH: i32 = 1 << 6;
    /// Another entity pushes it.
    pub const PUSH: i32 = 1 << 7;
    /// It gets on an entity.
    pub const RIDE: i32 = 1 << 8;
    /// An entity gets on it.
    pub const CARRY: i32 = 1 << 9;
    /// It makes a sound.
    pub const VOICE: i32 = 1 << 10;
    /// It strikes an entity.
    pub const ATTACK: i32 = 1 << 11;
    /// It shoots at an entity.
    pub const SHOOT: i32 = 1 << 12;
}

/// The plugin class did what was asked.
const DONE: u8 = 2;
/// Its answer is yes.
const YES: u8 = 4;

/// The plugin class behind an entity.
#[derive(Default)]
pub struct Own {
    /// Bits of what it answers.
    pub answers: i32,
    // What the running question is about.
    asked: Option<Box<Asked>>,
}

struct Asked {
    src: DamageSource,
    tick: u64,
    loud: bool,
    // The parent class did its part with these effects.
    ran: bool,
    fx: Vec<Effect>,
}

// What came of a question.
struct Outcome {
    yes: bool,
    ran: bool,
}

impl Clone for Own {
    fn clone(&self) -> Self {
        Self {
            answers: self.answers,
            asked: None,
        }
    }
}

impl std::fmt::Debug for Own {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Own")
            .field("answers", &self.answers)
            .finish_non_exhaustive()
    }
}

/// A sound a plugin class chose.
pub(crate) struct OwnVoice {
    /// The class leaves the sound as it is.
    pub usual: bool,
    pub sound: Option<String>,
    pub volume: Option<f32>,
    pub pitch: Option<f32>,
}

impl Default for OwnVoice {
    fn default() -> Self {
        Self {
            usual: true,
            sound: None,
            volume: None,
            pitch: None,
        }
    }
}

impl<P> Entity<P> {
    /// True when the plugin class behind this entity answers this.
    pub fn answers(&self, what: i32) -> bool {
        self.plugin_state()
            .is_some_and(|p| p.own.answers & what != 0)
    }

    // Asks the plugin class. None when the game goes on as usual.
    fn ask(&mut self, what: i32, build: impl FnOnce(&mut Payload)) -> Option<Answer> {
        if !self.answers(what) {
            return None;
        }
        let id = self.id;
        let answer = crate::lend(self, || {
            hooks::fire(ids::OWN_ENTITY, |p| {
                p.int(id).int(what);
                build(p);
            })
        })?;
        answer.has(DONE).then_some(answer)
    }

    // Asks about something the parent class can do while the question runs.
    fn ask_first(
        &mut self,
        what: i32,
        now: (&DamageSource, u64, bool),
        fx: &mut Vec<Effect>,
        build: impl FnOnce(&mut Payload),
    ) -> Option<Outcome> {
        if !self.answers(what) {
            return None;
        }
        let (src, tick, loud) = now;
        let asked = Box::new(Asked {
            src: *src,
            tick,
            loud,
            ran: false,
            fx: Vec::new(),
        });
        let before = self.plugin_state_mut().own.asked.replace(asked);
        let answer = self.ask(what, build);
        let own = &mut self.plugin_state_mut().own;
        let mut ran = false;
        if let Some(asked) = std::mem::replace(&mut own.asked, before) {
            fx.extend(asked.fx);
            ran = asked.ran;
        }
        answer.map(|a| Outcome {
            yes: a.has(YES),
            ran,
        })
    }

    /// Does what the parent class does. The plugin class calls it while it is asked.
    pub fn as_parent(
        &mut self,
        what: i32,
        amount: f32,
        other: Option<DamageSource>,
    ) -> Option<bool> {
        let mut asked = self.plugin_state_mut().own.asked.take()?;
        let src = other.unwrap_or(asked.src);
        asked.ran = true;
        let done = match what {
            method::HURT => self.hurt_now(&src, amount, asked.tick, &mut asked.fx),
            method::DIE if self.mob().is_some() => self.die_now(&src, asked.loud, &mut asked.fx),
            method::KILL => {
                self.kill_now(asked.tick, &mut asked.fx);
                true
            }
            _ => false,
        };
        self.plugin_state_mut().own.asked = Some(asked);
        Some(done)
    }

    pub(crate) fn own_hurt(
        &mut self,
        src: &DamageSource,
        amount: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> Option<bool> {
        self.ask_first(method::HURT, (src, tick, true), fx, |p| {
            source(p, src);
            p.double(f64::from(amount));
        })
        .map(|o| o.yes)
    }

    /// Says whether it is dead now and whether the parent class did it.
    pub(crate) fn own_death(
        &mut self,
        src: &DamageSource,
        loud: bool,
        fx: &mut Vec<Effect>,
    ) -> Option<(bool, bool)> {
        let out = self.ask_first(method::DIE, (src, 0, loud), fx, |p| source(p, src))?;
        let alive = self.mob().is_some_and(|m| m.health > 0.0);
        Some((!alive, out.ran))
    }

    pub(crate) fn own_kill(&mut self, tick: u64, fx: &mut Vec<Effect>) -> bool {
        let src = DamageSource::generic_kill();
        self.ask_first(method::KILL, (&src, tick, true), fx, |_| {})
            .is_some()
    }

    pub(crate) fn own_removed(&mut self, died: bool) {
        self.ask(method::REMOVE, |p| {
            p.int(i32::from(died));
        });
    }

    /// A player clicks the entity at a point. None when the game goes on as usual.
    pub fn own_click(&mut self, what: i32, player: i32, hand: u8, at: Vec3) -> Option<bool> {
        let answer = self.ask(what, |p| {
            p.int(player).int(i32::from(hand)).vec(at.to_array());
        })?;
        Some(answer.has(YES))
    }

    /// False when the plugin class keeps a player from picking the entity up.
    pub fn own_touch(&mut self, player: i32) -> bool {
        let answer = self.ask(method::TOUCH, |p| {
            p.int(player);
        });
        answer.is_none_or(|a| a.has(YES))
    }

    /// True when the plugin class strikes an entity its own way.
    pub fn own_attack(&mut self, target: i32) -> bool {
        let answer = self.ask(method::ATTACK, |p| {
            p.int(target);
        });
        answer.is_some()
    }

    /// True when the plugin class shoots at an entity its own way.
    pub(crate) fn own_shoot(&mut self, target: i32, power: f32) -> bool {
        let answer = self.ask(method::SHOOT, |p| {
            p.int(target).double(f64::from(power));
        });
        answer.is_some()
    }

    // What the plugin class makes of a push by another entity.
    pub(crate) fn own_push(&mut self, by: i32, push: Option<Vec3>) -> Option<Vec3> {
        let asked = self.ask(method::PUSH, |p| {
            p.int(by).vec(push.unwrap_or(Vec3::ZERO).to_array());
        });
        let Some(mut a) = asked else {
            return push;
        };
        let v = Vec3::new(a.double()?, a.double()?, a.double()?);
        (v != Vec3::ZERO && v.to_array().iter().all(|n| n.is_finite())).then_some(v)
    }

    /// False when the plugin class refuses a ride with another entity.
    pub fn own_ride(&mut self, what: i32, with: i32, force: bool) -> bool {
        let answer = self.ask(what, |p| {
            p.int(with).int(i32::from(force));
        });
        answer.is_none_or(|a| a.has(YES))
    }

    // The sound of the plugin class. Zero is ambient and one is hurt and two is death.
    pub(crate) fn own_voice(&mut self, which: i32, src: Option<&DamageSource>) -> Option<OwnVoice> {
        let mut a = self.ask(method::VOICE, |p| {
            p.int(which);
            if let Some(src) = src {
                source(p, src);
            }
        })?;
        let usual = !a.has(YES);
        let sound = a.str()?;
        let mut number = || a.double().filter(|v| !v.is_nan()).map(|v| v as f32);
        Some(OwnVoice {
            usual,
            sound: (!sound.is_empty()).then_some(sound),
            volume: number(),
            pitch: number(),
        })
    }
}

fn source(p: &mut Payload, src: &DamageSource) {
    if let Some(hooks) = crate::entity::hurt_hooks() {
        p.raw(&(hooks.source)(src));
    }
}

#[cfg(test)]
#[path = "own_tests.rs"]
mod tests;
