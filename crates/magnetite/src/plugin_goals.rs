// Goal selectors of mobs for the Paper MobGoals API. Every call needs the main window.

use crate::game::{Game, GameEntity};
use crate::host::GameHost;
use magnetite_entity::mob::GoalCall;
use magnetite_entity::{Aabb, BlockView, Effect, Mob, NearEntity, NearPlayer, Vec3};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_lattice::ChunkMap;
use magnetite_world::ChunkPos;

/// Sub operations of the mob goals host call.
pub(crate) mod sub {
    pub const LIST: i32 = 0;
    pub const REMOVE: i32 = 1;
    pub const ADD: i32 = 2;
    pub const DRAIN: i32 = 3;
    pub const ANSWER: i32 = 4;
    pub const RESTORE: i32 = 5;
    pub const CALL: i32 = 6;
}

// Chunks around a mob whose entities a vanilla goal a plugin runs may see.
const SEEN_CHUNKS: i32 = 3;

// The world as a vanilla goal run by a plugin sees it.
pub(crate) struct GoalLevel<'a> {
    reader: crate::explosion::Reader<'a>,
    tick: u64,
    world: crate::blocks::WorldInfo,
    players: Vec<NearPlayer>,
    spectators: Vec<i32>,
    near: Vec<NearEntity>,
}

impl BlockView for GoalLevel<'_> {
    fn border(&self) -> Option<magnetite_entity::Edges> {
        self.world.edges()
    }

    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.reader.block(x, y, z)
    }
}

impl magnetite_entity::Level for GoalLevel<'_> {
    fn tick(&self) -> u64 {
        self.tick
    }

    fn game_time(&self) -> i64 {
        self.world.game_time
    }

    fn day_time(&self) -> i64 {
        self.world.day_time
    }

    fn is_day(&self) -> bool {
        self.world.sky_darken < 4
    }

    fn difficulty(&self) -> u8 {
        crate::survival::rules::difficulty()
    }

    fn mob_griefing(&self) -> bool {
        self.world.rules.is_none_or(|r| r.mob_griefing)
    }

    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.nearest_player_where(pos, range, &|_| true)
    }

    fn nearest_player_where(
        &self,
        pos: Vec3,
        range: f64,
        test: &dyn Fn(&NearPlayer) -> bool,
    ) -> Option<NearPlayer> {
        self.players
            .iter()
            .filter(|p| !self.spectator(p.id) && test(p))
            .map(|p| (p, p.pos.distance_sqr(pos)))
            .filter(|(_, d)| *d <= range * range)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(p, _)| *p)
    }

    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.players.iter().find(|p| p.id == id).copied()
    }

    fn spectator(&self, id: i32) -> bool {
        self.spectators.contains(&id)
    }

    fn living(&self, id: i32) -> Option<NearPlayer> {
        let n = self.near.iter().find(|n| n.id == id && n.alive)?;
        magnetite_entity::is_living_kind(n.kind).then(|| NearPlayer {
            id,
            pos: n.pos,
            eye_height: f64::from(n.size.eye),
            attackable: n.attackable,
        })
    }

    fn entities_near(&self, area: &Aabb, out: &mut Vec<NearEntity>) {
        let inside = |p: Vec3| {
            (area.min.x..=area.max.x).contains(&p.x)
                && (area.min.y..=area.max.y).contains(&p.y)
                && (area.min.z..=area.max.z).contains(&p.z)
        };
        out.extend(self.near.iter().filter(|n| inside(n.pos)).copied());
    }

    fn kind_of(&self, id: i32) -> Option<u32> {
        self.near.iter().find(|n| n.id == id).map(|n| n.kind)
    }
}

/// What is around an entity in the active world.
pub(crate) struct Surroundings {
    tick: u64,
    world: crate::blocks::WorldInfo,
    players: Vec<NearPlayer>,
    spectators: Vec<i32>,
    near: Vec<NearEntity>,
}

impl Surroundings {
    /// Looks around an entity.
    pub(crate) fn of(g: &Game, id: i32) -> Option<Self> {
        let (players, near) = near_mob(g, id)?;
        let watches = |p: &&NearPlayer| g.ent(p.id).is_some_and(crate::survival::is_spectator);
        Some(Self {
            tick: g.tick,
            world: g.world_info(),
            spectators: players.iter().filter(watches).map(|p| p.id).collect(),
            players,
            near,
        })
    }

    /// Adds one more entity that is known by its id.
    pub(crate) fn with(mut self, n: Option<NearEntity>) -> Self {
        let known = |n: &NearEntity| self.near.iter().any(|o| o.id == n.id);
        let new = n.filter(|n| !known(n));
        self.near.extend(new);
        self
    }

    /// The level with the blocks of the active world.
    pub(crate) fn level(self, chunks: &ChunkMap) -> GoalLevel<'_> {
        GoalLevel {
            reader: crate::explosion::Reader(chunks),
            tick: self.tick,
            world: self.world,
            players: self.players,
            spectators: self.spectators,
            near: self.near,
        }
    }
}

// Players of a world and the entities near a mob.
fn near_mob(g: &Game, id: i32) -> Option<(Vec<NearPlayer>, Vec<NearEntity>)> {
    // Safe because the main window runs with no stage touching entities.
    let me = unsafe { g.entities.get_shared(id) }?;
    let (dim, at) = (me.dim, ChunkPos::of_block(me.pos.x, me.pos.z));
    let player_kind = magnetite_data::entities::by_name("minecraft:player").map(|k| k.id);
    let attackable = |e: &crate::game::GameEntity| {
        e.player().is_none_or(|p| {
            matches!(
                p.game_mode,
                magnetite_command::GameMode::Survival | magnetite_command::GameMode::Adventure
            )
        })
    };
    let mut players = Vec::new();
    for &p in g.views.keys() {
        // Safe because the main window runs with no stage touching entities.
        if let Some(e) = unsafe { g.entities.get_shared(p) }
            && e.dim == dim
            && e.is_alive()
        {
            players.push(NearPlayer {
                id: p,
                pos: e.pos,
                eye_height: e.eye_height(),
                attackable: attackable(e),
            });
        }
    }
    let mut near = Vec::new();
    for cx in at.x - SEEN_CHUNKS..=at.x + SEEN_CHUNKS {
        for cz in at.z - SEEN_CHUNKS..=at.z + SEEN_CHUNKS {
            let Some(c) = g.chunks.get(&ChunkPos::new(cx, cz)) else {
                continue;
            };
            // Safe because the main window runs alone.
            for &n in &unsafe { c.get() }.entities {
                // Safe because the main window runs with no stage touching entities.
                let Some(e) = (unsafe { g.entities.get_shared(n) }) else {
                    continue;
                };
                if e.removed {
                    continue;
                }
                let (love, adult) = e
                    .mob()
                    .map_or((false, true), |m| (m.x.love > 0, m.x.age >= 0));
                near.push(NearEntity {
                    id: n,
                    kind: e.kind.id,
                    size: e.size(),
                    pos: e.pos,
                    alive: e.is_alive(),
                    attackable: attackable(e),
                    is_player: Some(e.kind.id) == player_kind,
                    love,
                    adult,
                });
            }
        }
    }
    Some((players, near))
}

/// Runs one method of a vanilla goal for a plugin. None if absent.
fn call_goal(g: &mut Game, id: i32, uid: u32, call: GoalCall) -> Option<bool> {
    let dim = g.dim_of(id);
    g.with_dim(dim, |g| {
        let level = Surroundings::of(g, id)?.level(&g.chunks);
        let mut fx: Vec<Effect> = Vec::new();
        let out = g
            .entities
            .get_mut(id)
            .filter(|e| !e.removed)?
            .call_goal(uid, call, &level, &mut fx);
        if !fx.is_empty() {
            g.apply_effects(fx);
        }
        out
    })
    .flatten()
}

/// Answer bits of a plugin goal answer.
const HAS_USE: i32 = 1;
const HAS_STAY: i32 = 2;
/// Most mobs one drain or answer call may name.
const MOST: i32 = 65_536;

impl GameHost {
    // Runs on the goal selector of a mob.
    fn with_mob<R>(&self, id: i32, f: impl FnOnce(&mut Mob) -> R) -> Result<R, i32> {
        self.with_entity(id, |e| e.mob_mut().map(f))
    }

    // Runs on an entity that is a mob.
    fn with_entity<R>(
        &self,
        id: i32,
        f: impl FnOnce(&mut GameEntity) -> Option<R>,
    ) -> Result<R, i32> {
        let mut f = Some(f);
        let lent = crate::lent::with(id, |e| f.take()?(e));
        if let Some(r) = lent {
            return r.ok_or(-1);
        }
        let f = f.ok_or(-1)?;
        let live = crate::world_access::game_mut(|g| {
            g.entities
                .get_mut(id)
                .is_some_and(|e| e.mob_mut().is_some())
        })
        .ok_or(-2)?;
        if live {
            return crate::world_access::game_mut(|g| g.entities.get_mut(id).and_then(f))
                .flatten()
                .ok_or(-1);
        }
        self.change_queued(id, |_, e| f(e)).flatten().ok_or(-1)
    }

    /// Handles the mob goals host call.
    pub(crate) fn plugin_goals(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        match r.int().ok_or(-1)? {
            sub::LIST => {
                let id = r.int().ok_or(-1)?;
                let goals = self.with_entity(id, |e| e.list_goals())?;
                w.int(goals.len() as i32);
                for g in goals {
                    w.int(g.uid as i32)
                        .str(g.key)
                        .int(g.priority)
                        .int(i32::from(g.flags))
                        .int(i32::from(g.running))
                        .int(g.plugin.unwrap_or(-1));
                }
            }
            sub::REMOVE => {
                let id = r.int().ok_or(-1)?;
                let n = r.int().ok_or(-1)?.clamp(0, 4096);
                let mut uids = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    uids.push(r.int().ok_or(-1)? as u32);
                }
                let removed = self.with_mob(id, |m| m.remove_goals(&uids))?;
                w.int(removed as i32);
            }
            sub::ADD => {
                let id = r.int().ok_or(-1)?;
                let goal = r.int().ok_or(-1)?;
                let priority = r.int().ok_or(-1)?;
                let flags = r.int().ok_or(-1)?.clamp(0, 255) as u8;
                let uid = self.with_mob(id, |m| m.add_plugin_goal(goal, priority, flags))?;
                w.int(uid as i32);
            }
            sub::RESTORE => {
                let id = r.int().ok_or(-1)?;
                let uid = r.int().ok_or(-1)? as u32;
                let priority = r.int().ok_or(-1)?;
                let back = self.with_mob(id, |m| m.restore_goal(uid, priority))?;
                w.int(i32::from(back));
            }
            sub::CALL => {
                let id = r.int().ok_or(-1)?;
                let uid = r.int().ok_or(-1)? as u32;
                let call = match r.int().ok_or(-1)? {
                    0 => GoalCall::CanUse,
                    1 => GoalCall::CanContinue,
                    2 => GoalCall::Start,
                    3 => GoalCall::Stop,
                    4 => GoalCall::Tick,
                    _ => return Err(-1),
                };
                let out = crate::world_access::game_mut(|g| call_goal(g, id, uid, call))
                    .ok_or(-2)?
                    .ok_or(-1)?;
                w.int(i32::from(out));
            }
            sub::DRAIN => {
                let n = r.int().ok_or(-1)?.clamp(0, MOST);
                w.int(n);
                for _ in 0..n {
                    let id = r.int().ok_or(-1)?;
                    w.int(id);
                    match self.with_mob(id, |m| m.drain_plugin_goals()) {
                        Ok(states) => {
                            w.int(1).int(states.len() as i32);
                            for s in states {
                                w.int(s.id)
                                    .int(i32::from(s.running))
                                    .int(i32::from(s.asked))
                                    .bytes(&s.events);
                            }
                        }
                        Err(-2) => return Err(-2),
                        // A mob that died or unloaded took its plugin goals with it.
                        Err(_) => {
                            w.int(0);
                        }
                    }
                }
            }
            sub::ANSWER => {
                let n = r.int().ok_or(-1)?.clamp(0, MOST);
                for _ in 0..n {
                    let id = r.int().ok_or(-1)?;
                    let goal = r.int().ok_or(-1)?;
                    let has = r.int().ok_or(-1)?;
                    let mut flag = |bit: i32| -> Result<Option<bool>, i32> {
                        if has & bit == 0 {
                            return Ok(None);
                        }
                        Ok(Some(r.int().ok_or(-1)? != 0))
                    };
                    let can_use = flag(HAS_USE)?;
                    let can_stay = flag(HAS_STAY)?;
                    if self.with_mob(id, |m| m.answer_plugin_goal(goal, can_use, can_stay))
                        == Err(-2)
                    {
                        return Err(-2);
                    }
                }
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::test_server::TestServer;
    use magnetite_world::ChunkPos;

    fn call(s: &TestServer, op: i32, body: impl FnOnce(&mut WireWriter)) -> Result<Vec<u8>, i32> {
        let mut req = WireWriter::new();
        req.int(op);
        body(&mut req);
        let req = req.finish();
        let mut out = WireWriter::new();
        crate::world_access::bind(&s.game);
        let res = s
            .game
            .host
            .plugin_goals(&mut WireReader::new(&req), &mut out);
        crate::world_access::unbind();
        res.map(|()| out.finish())
    }

    #[test]
    fn plugins_list_remove_and_run_goals_of_a_mob() {
        let mut s = TestServer::new("plugin-goals");
        for x in -1..=1 {
            for z in -1..=1 {
                s.game.ensure_chunk(ChunkPos::new(x, z));
            }
        }
        s.join(0, 1, false);
        s.tick();
        let player = *s.game.views.keys().next().expect("joined");
        let pos = s.game.entities.get(player).unwrap().pos;
        let cow = magnetite_entity::new_mob(
            0,
            magnetite_data::entities::by_name("minecraft:cow").unwrap(),
            magnetite_entity::Vec3::new(pos.x + 3.0, pos.y, pos.z),
            magnetite_entity::entity_rng(),
        )
        .expect("a cow");
        let id = s.game.add_entity(magnetite_entity::spawned(cow));
        s.tick();
        let out = call(&s, sub::LIST, |w| {
            w.int(id);
        })
        .expect("list");
        let mut r = WireReader::new(&out);
        let n = r.int().unwrap();
        let mut float = None;
        for _ in 0..n {
            let uid = r.int().unwrap();
            let key = r.str().unwrap().to_owned();
            r.int();
            r.int();
            r.int();
            assert_eq!(r.int(), Some(-1));
            if key == "float" {
                float = Some(uid);
            }
        }
        let float = float.expect("cows float");
        let out = call(&s, sub::REMOVE, |w| {
            w.int(id).int(1).int(float);
        })
        .unwrap();
        assert_eq!(WireReader::new(&out).int(), Some(1));
        let out = call(&s, sub::ADD, |w| {
            w.int(id).int(3).int(0).int(1 | 2);
        })
        .unwrap();
        assert!(WireReader::new(&out).int().unwrap() >= 0);
        // The selector asks for an answer.
        for _ in 0..4 {
            s.tick();
        }
        let drain = |s: &TestServer| {
            let out = call(s, sub::DRAIN, |w| {
                w.int(1).int(id);
            })
            .unwrap();
            let mut r = WireReader::new(&out);
            assert_eq!(r.int(), Some(1));
            assert_eq!(r.int(), Some(id));
            assert_eq!(r.int(), Some(1));
            assert_eq!(r.int(), Some(1));
            assert_eq!(r.int(), Some(3));
            let running = r.int().unwrap() != 0;
            let asked = r.int().unwrap();
            (running, asked, r.bytes().unwrap().to_vec())
        };
        let (running, asked, _) = drain(&s);
        assert!(!running);
        assert!(asked & i32::from(magnetite_entity::mob::ASKED_USE) != 0);
        call(&s, sub::ANSWER, |w| {
            w.int(1).int(id).int(3).int(HAS_USE).int(1);
        })
        .unwrap();
        for _ in 0..4 {
            s.tick();
        }
        let (running, _, events) = drain(&s);
        assert!(running);
        assert_eq!(
            events.first(),
            Some(&magnetite_entity::mob::plugin_event::START)
        );
        // A mob that is gone answers with no goals.
        let out = call(&s, sub::DRAIN, |w| {
            w.int(1).int(id + 100_000);
        })
        .unwrap();
        let mut r = WireReader::new(&out);
        r.int();
        r.int();
        assert_eq!(r.int(), Some(0));
        // Off the main window nothing answers.
        let mut req = WireWriter::new();
        req.int(sub::LIST).int(id);
        let req = req.finish();
        assert_eq!(
            s.game
                .host
                .plugin_goals(&mut WireReader::new(&req), &mut WireWriter::new()),
            Err(-2)
        );
    }

    // The number and key of each listed goal of a mob.
    fn listed(s: &TestServer, id: i32) -> Vec<(i32, String, bool)> {
        let out = call(s, sub::LIST, |w| {
            w.int(id);
        })
        .expect("list");
        let mut r = WireReader::new(&out);
        let n = r.int().unwrap();
        (0..n)
            .map(|_| {
                let uid = r.int().unwrap();
                let key = r.str().unwrap().to_owned();
                r.int();
                r.int();
                let running = r.int().unwrap() != 0;
                r.int();
                (uid, key, running)
            })
            .collect()
    }

    fn run(s: &TestServer, id: i32, uid: i32, what: i32) -> Result<bool, i32> {
        call(s, sub::CALL, |w| {
            w.int(id).int(uid).int(what);
        })
        .map(|out| WireReader::new(&out).int() == Some(1))
    }

    #[test]
    fn plugins_run_vanilla_goals_like_paper_vanilla_goals() {
        let mut s = TestServer::new("plugin-goals-call");
        for x in -1..=1 {
            for z in -1..=1 {
                s.game.ensure_chunk(ChunkPos::new(x, z));
            }
        }
        s.join(0, 1, false);
        s.tick();
        let player = *s.game.views.keys().next().expect("joined");
        let pos = s.game.entities.get(player).unwrap().pos;
        let (x, y, z) = (pos.x as i32 + 4, pos.y as i32, pos.z as i32);
        // A column of water five high.
        s.game.run_command(
            None,
            &format!(
                "fill {x} {y} {z} {} {} {} minecraft:water",
                x + 2,
                y + 4,
                z + 2
            ),
        );
        let new_cow = |s: &mut TestServer, at: Vec3| {
            let cow = magnetite_entity::new_mob(
                0,
                magnetite_data::entities::by_name("minecraft:cow").unwrap(),
                at,
                magnetite_entity::entity_rng(),
            )
            .expect("a cow");
            s.game.add_entity(magnetite_entity::spawned(cow))
        };
        let wet = new_cow(
            &mut s,
            Vec3::new(f64::from(x) + 1.5, f64::from(y), f64::from(z) + 1.5),
        );
        let dry = new_cow(&mut s, Vec3::new(pos.x - 8.0, pos.y, pos.z));
        s.tick();
        let float = |s: &TestServer, id: i32| {
            listed(s, id)
                .into_iter()
                .find(|g| g.1 == "float")
                .expect("cows float")
        };
        let (wet_float, _, _) = float(&s, wet);
        let (dry_float, _, _) = float(&s, dry);
        assert_eq!(run(&s, wet, wet_float, 0), Ok(true), "under water");
        assert_eq!(run(&s, dry, dry_float, 0), Ok(false), "on land");
        // Start and stop leave the selector state alone.
        let (look, _, running) = listed(&s, dry)
            .into_iter()
            .find(|g| g.1 == "look_at_player")
            .expect("cows look at players");
        assert!(!running);
        assert_eq!(run(&s, dry, look, 2), Ok(true));
        assert_eq!(run(&s, dry, look, 4), Ok(true));
        assert_eq!(run(&s, dry, look, 3), Ok(true));
        assert!(!listed(&s, dry).into_iter().any(|g| g.0 == look && g.2));
        // A goal a plugin took out still runs for the plugin that holds it.
        call(&s, sub::REMOVE, |w| {
            w.int(wet).int(1).int(wet_float);
        })
        .expect("remove");
        s.tick();
        s.tick();
        assert!(!listed(&s, wet).iter().any(|g| g.0 == wet_float));
        assert_eq!(run(&s, wet, wet_float, 0), Ok(true));
        assert_eq!(run(&s, wet, wet_float, 4), Ok(true));
        // Unknown goals, plugin goals and bad calls answer with an error.
        assert_eq!(run(&s, wet, 9999, 0), Err(-1));
        let out = call(&s, sub::ADD, |w| {
            w.int(wet).int(7).int(0).int(1);
        })
        .expect("add");
        let plugin = WireReader::new(&out).int().unwrap();
        assert_eq!(run(&s, wet, plugin, 0), Err(-1));
        assert_eq!(run(&s, wet, wet_float, 9), Err(-1));
        // Off the main window nothing runs.
        let mut req = WireWriter::new();
        req.int(sub::CALL).int(wet).int(wet_float).int(0);
        let req = req.finish();
        assert_eq!(
            s.game
                .host
                .plugin_goals(&mut WireReader::new(&req), &mut WireWriter::new()),
            Err(-2)
        );
    }
}
