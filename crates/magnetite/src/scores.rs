// Scoreboard objectives that follow players.

use crate::game::{Game, GameEntity};
use crate::names::Look;
use magnetite_command::score::Scoreboard;
use std::collections::HashMap;
use std::sync::Arc;

// Criteria that mirror a value of the player, in the order of a reading.
const VALUES: [&str; 6] = ["health", "food", "air", "armor", "xp", "level"];

/// What the objectives of the server follow.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Watch {
    /// Criteria name of every followed statistic by stat type and value.
    stats: HashMap<(i32, i32), String>,
    /// Whether an objective mirrors each value.
    values: [bool; 6],
}

/// The criteria of the objectives and what they follow, kept between ticks.
#[derive(Default)]
pub(crate) struct Following {
    criteria: Vec<String>,
    /// What they follow, none while no objective follows players.
    pub watch: Option<Arc<Watch>>,
    teams: u64,
}

// A change an objective has to see.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Change {
    Add(i32),
    Set(i32),
}

// The values of a player as of its last tick.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Seen {
    /// A new or respawned player, whose values all count as changed.
    #[default]
    Fresh,
    /// Nobody looked, so the next reading only counts as a start.
    Unwatched,
    Read([i32; 6]),
}

/// What a player did that objectives still have to see.
#[derive(Debug, Default)]
pub(crate) struct Tally {
    /// What the objectives follow, none while they follow nothing.
    pub watch: Option<Arc<Watch>>,
    seen: Seen,
    stats: Vec<((i32, i32), Change)>,
    values: Vec<(usize, i32)>,
}

impl Tally {
    /// Notes that a statistic grew.
    pub(crate) fn added(&mut self, key: (i32, i32), amount: i32) {
        self.note(key, Change::Add(amount));
    }

    /// Notes that a statistic went back to zero.
    pub(crate) fn cleared(&mut self, key: (i32, i32)) {
        self.note(key, Change::Set(0));
    }

    fn note(&mut self, key: (i32, i32), change: Change) {
        if let Some(w) = &self.watch
            && w.stats.contains_key(&key)
        {
            self.stats.push((key, change));
        }
    }

    /// Makes every value count as changed.
    pub(crate) fn renew(&mut self) {
        self.seen = Seen::Fresh;
    }
}

// The statistic a criteria name stands for, such as minecraft.mined and minecraft.stone.
fn stat_of(criteria: &str) -> Option<(i32, i32)> {
    let (kind, value) = criteria.split_once(':')?;
    let kind = crate::stats::kind_named(&kind.replacen('.', ":", 1))?;
    let value = crate::stats::value_id(kind, &value.replacen('.', ":", 1))?;
    Some((kind as i32, value))
}

impl Watch {
    fn of(criteria: &[String]) -> Option<Arc<Self>> {
        let mut w = Self::default();
        for c in criteria {
            if let Some(i) = VALUES.iter().position(|v| v == c) {
                w.values[i] = true;
            } else if let Some(key) = stat_of(c) {
                w.stats.insert(key, c.clone());
            }
        }
        (w != Self::default()).then(|| Arc::new(w))
    }
}

/// Reads the values of a player that objectives mirror, once per tick.
pub(crate) fn read_values(e: &mut GameEntity) {
    let Some(p) = e.player_mut() else {
        return;
    };
    let tally = &mut p.stats.tally;
    let Some(w) = &tally.watch else {
        tally.seen = Seen::Unwatched;
        return;
    };
    let st = &p.survival;
    let health = st.health + st.absorption;
    let rest = [
        st.food,
        st.air,
        st.attrs.value("armor").floor() as i32,
        st.xp_total,
        st.xp_level,
    ];
    let mut now = [health.to_bits() as i32, 0, 0, 0, 0, 0];
    now[1..].copy_from_slice(&rest);
    for (i, wanted) in w.values.iter().enumerate() {
        let changed = match tally.seen {
            Seen::Fresh => true,
            Seen::Unwatched => false,
            Seen::Read(old) => old[i] != now[i],
        };
        if *wanted && changed {
            let score = if i == 0 { health.ceil() as i32 } else { now[i] };
            tally.values.push((i, score));
        }
    }
    tally.seen = Seen::Read(now);
}

impl Game {
    /// Moves what players did since the last tick into the objectives that follow it.
    pub(crate) fn settle_scores(&mut self) {
        let board = &self.world.cmd.scoreboard;
        let follows = board.objectives.values().map(|o| o.criteria.as_str());
        let follows = follows.filter(|c| !matches!(*c, "dummy" | "trigger"));
        if !follows.clone().eq(self.following.criteria.iter()) {
            self.following.criteria = follows.map(str::to_owned).collect();
            let watch = Watch::of(&self.following.criteria);
            if watch != self.following.watch {
                self.following.watch = watch;
                for &id in self.views.keys() {
                    if let Some(p) = self.entities.get_mut(id).and_then(|e| e.player_mut()) {
                        p.stats.tally.watch = self.following.watch.clone();
                    }
                }
            }
        }
        self.dress_players();
        let Some(watch) = self.following.watch.clone() else {
            return;
        };
        for &id in self.views.keys() {
            let Some(p) = self.entities.get_mut(id).and_then(|e| e.player_mut()) else {
                continue;
            };
            let tally = &mut p.stats.tally;
            if tally.stats.is_empty() && tally.values.is_empty() {
                continue;
            }
            let name = &p.link.profile.name;
            let board = &mut self.world.cmd.scoreboard;
            for (key, change) in tally.stats.drain(..) {
                if let Some(criteria) = watch.stats.get(&key) {
                    board.for_criteria(criteria, name, |old| match change {
                        Change::Add(n) => old.wrapping_add(n),
                        Change::Set(n) => n,
                    });
                }
            }
            for (i, value) in tally.values.drain(..) {
                board.for_criteria(VALUES[i], name, |_| value);
            }
        }
    }

    /// Lets a joining player know its team and what objectives follow.
    pub(crate) fn follow_player(&self, e: &mut GameEntity) {
        if let Some(p) = e.player_mut() {
            p.stats.tally.watch = self.following.watch.clone();
            p.survival.look = look_of(&self.world.cmd.scoreboard, &p.link.profile.name);
        }
    }

    // Gives players the look of their team once a team changed.
    fn dress_players(&mut self) {
        let board = &self.world.cmd.scoreboard;
        if board.teams_version() == self.following.teams {
            return;
        }
        self.following.teams = board.teams_version();
        for &id in self.views.keys() {
            if let Some(p) = self.entities.get_mut(id).and_then(|e| e.player_mut()) {
                p.survival.look = look_of(board, &p.link.profile.name);
            }
        }
    }
}

// The look of a player by name, none without a team.
fn look_of(board: &Scoreboard, name: &str) -> Option<Arc<Look>> {
    board.team_of(name).map(|t| Arc::new(Look::of(t)))
}

/// Adds one to the score of a holder in every objective with a criteria.
pub(crate) fn count(board: &mut Scoreboard, criteria: &str, holder: &str) {
    board.for_criteria(criteria, holder, |old| old.wrapping_add(1));
}
