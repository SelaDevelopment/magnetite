// Plugins hide players and entities from each other.

use crate::game::test_server::TestServer;
use magnetite_entity::plugin_hooks::{self as hooks, fake, ids};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::packets::play::{
    AddEntity, PlayerInfoRemove, PlayerInfoUpdate, RemoveEntities,
};
use magnetite_protocol::{Decode, Packet};
use uuid::Uuid;

const CANCELLED: u8 = 1;

struct World {
    s: TestServer,
    /// Entity ids of the players in join order.
    ids: Vec<i32>,
}

/// What one player was sent.
#[derive(Debug, Default, PartialEq)]
struct Got {
    spawned: Vec<i32>,
    gone: Vec<i32>,
    listed: Vec<Uuid>,
    unlisted: Vec<Uuid>,
}

impl World {
    fn new(name: &str, players: usize) -> Self {
        let mut w = Self {
            s: TestServer::new(name),
            ids: Vec::new(),
        };
        // Animals would mix with the players.
        w.s.game.run_console_capture("gamerule spawn_mobs false");
        w.s.game.run_console_capture("kill @e[type=!player]");
        for _ in 0..players {
            w.join();
        }
        w
    }

    fn join(&mut self) {
        let n = self.ids.len();
        self.s.join(n, 1, false);
        for _ in 0..200 {
            self.s.tick();
            let id = self.s.game.views.keys().find(|id| !self.ids.contains(id));
            let Some(&id) = id else {
                continue;
            };
            let others = self.ids.iter().all(|o| {
                let hidden = !self.s.game.host.sight.sees(id, *o);
                hidden || self.s.game.views[&id].tracks(*o)
            });
            if others && self.s.game.views[&id].sent_chunks().next().is_some() {
                self.ids.push(id);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("player {n} never saw the others");
    }

    fn call(&self, build: impl FnOnce(&mut WireWriter)) -> Vec<i32> {
        let mut w = WireWriter::new();
        build(&mut w);
        let bytes = w.finish();
        let mut out = WireWriter::new();
        self.s
            .game
            .host
            .plugin_sight(&mut WireReader::new(&bytes), &mut out)
            .expect("sight call");
        let out = out.finish();
        let mut r = WireReader::new(&out);
        std::iter::from_fn(|| r.int()).collect()
    }

    fn set(&self, viewer: usize, player: usize, visible: bool, plugin: &str) -> bool {
        let answer = self.call(|w| {
            w.int(3).int(self.ids[player]).int(self.ids[viewer]);
            w.int(i32::from(visible)).int(1).str(plugin);
        });
        answer == [1]
    }

    fn uuid(&self, player: usize) -> Uuid {
        self.s.game.views[&self.ids[player]].link.uuid()
    }

    fn got(&mut self, player: usize) -> Got {
        let mut got = Got::default();
        for p in self.s.packets(player) {
            let mut r = p.as_slice();
            match magnetite_protocol::read_varint(&mut r).expect("packet id") {
                AddEntity::ID => got.spawned.push(AddEntity::decode(&mut r).expect("add").id),
                RemoveEntities::ID => {
                    let p = RemoveEntities::decode(&mut r).expect("remove");
                    got.gone.extend(p.ids.iter().map(|v| v.0));
                }
                PlayerInfoUpdate::ID if r.first().is_some_and(|a| a & 1 == 1) => {
                    let p = PlayerInfoUpdate::decode(&mut r).expect("info");
                    got.listed.extend(p.entries.iter().map(|e| e.uuid));
                }
                PlayerInfoRemove::ID => {
                    let p = PlayerInfoRemove::decode(&mut r).expect("info remove");
                    got.unlisted.extend(p.uuids);
                }
                _ => {}
            }
        }
        got
    }

    fn tick(&mut self) {
        self.s.tick();
    }
}

#[test]
fn a_hidden_player_leaves_the_screen_and_the_tab_list() {
    let mut w = World::new("sight-hide", 2);
    let (hidden, uuid) = (w.ids[1], w.uuid(1));
    w.s.drain();
    assert!(w.set(0, 1, false, "a"));
    assert!(!w.set(0, 1, false, "b"), "it is hidden already");
    w.tick();
    let got = w.got(0);
    assert_eq!((got.gone, got.unlisted), (vec![hidden], vec![uuid]));
    assert!(!w.s.game.views[&w.ids[0]].tracks(hidden));
    assert!(w.s.game.views[&hidden].tracks(w.ids[0]), "only one way");
    assert_eq!(w.got(1).gone, Vec::<i32>::new());
    for _ in 0..5 {
        w.tick();
    }
    assert_eq!(w.got(0), Got::default(), "nothing about the hidden player");
    assert!(!w.set(0, 1, true, "a"), "the other plugin still hides it");
    assert!(w.set(0, 1, true, "b"));
    w.tick();
    let got = w.got(0);
    assert_eq!((got.spawned, got.listed), (vec![hidden], vec![uuid]));
    assert!(!w.set(0, 0, false, "a"), "nobody hides from itself");
}

#[test]
fn a_hidden_player_leaves_without_a_trace() {
    let mut w = World::new("sight-quit", 3);
    let (hidden, uuid) = (w.ids[2], w.uuid(2));
    w.set(0, 2, false, "a");
    w.tick();
    w.s.drain();
    w.s.game.quit(hidden);
    w.tick();
    assert_eq!(w.got(0).unlisted, Vec::<Uuid>::new());
    assert_eq!(w.got(1).unlisted, vec![uuid]);
    assert!(w.s.game.host.sight.rules().is_none(), "the rule went too");
}

#[test]
fn players_enter_and_leave_the_world_once() {
    let mut w = World::new("sight-world", 1);
    fake::listen();
    w.join();
    let id = w.ids[1];
    let about = |event: u16| {
        let fired = fake::fired();
        let same = fired.iter().filter(|(kind, _)| *kind == event);
        same.filter(|(_, p)| fake::read(p).int() == Some(id))
            .count()
    };
    assert_eq!(about(ids::ADD_TO_WORLD), 1);
    w.s.game.quit(id);
    assert_eq!(about(ids::REMOVE_FROM_WORLD), 1);
}

#[test]
fn players_that_join_do_not_see_who_is_hidden_by_default() {
    let mut w = World::new("sight-default", 2);
    let (hidden, uuid) = (w.ids[1], w.uuid(1));
    let told = w.call(|o| {
        o.int(2).int(hidden).int(0);
    });
    assert_eq!(told, [1, w.ids[0]], "one player lost sight of it");
    w.join();
    let got = w.got(2);
    assert!(!got.listed.contains(&uuid) && !got.spawned.contains(&hidden));
    assert!(got.listed.contains(&w.uuid(0)));
    // A plugin shows it to one player.
    w.s.drain();
    assert!(w.set(2, 1, true, "a"));
    w.tick();
    assert_eq!(w.got(2).listed, [uuid]);
    assert_eq!(w.got(0), Got::default());
    let hides = w.call(|o| {
        o.int(4).int(w.ids[2]);
    });
    assert_eq!(hides, [0], "a rule that shows hides nothing");
    let told = w.call(|o| {
        o.int(2).int(hidden).int(1);
    });
    assert_eq!(told, [1, w.ids[0]], "the other one saw it already");
    w.tick();
    assert_eq!(w.got(0).listed, [uuid]);
    let saved = w.s.game.entities.get(hidden).expect("player");
    let kept = saved.nbt_rest.as_ref();
    assert!(kept.is_none_or(|n| n.get("Bukkit.visibleByDefault").is_none()));
}

#[test]
fn an_entity_hidden_by_default_stays_hidden_after_a_restart() {
    let w = World::new("sight-saved", 1);
    let kind = "minecraft:pig";
    let pos = magnetite_entity::Vec3::new(0.5, 70.0, 0.5);
    let info = magnetite_data::entities::by_name(kind).expect("pig");
    let mut pig: crate::game::GameEntity = magnetite_entity::spawned(
        magnetite_entity::new_mob(5000, info, pos, magnetite_entity::entity_rng()).expect("pig"),
    );
    w.s.game.host.sight.load(&pig);
    assert!(w.s.game.host.sight.sees(w.ids[0], pig.id));
    pig.nbt_rest.get_or_insert_with(Default::default).insert(
        "Bukkit.visibleByDefault".into(),
        magnetite_nbt::Tag::Byte(0),
    );
    w.s.game.host.sight.load(&pig);
    assert!(!w.s.game.host.sight.sees(w.ids[0], pig.id));
}

fn of(kind: u16) -> Vec<Vec<u8>> {
    let all = fake::fired().into_iter();
    all.filter(|(k, _)| *k == kind).map(|(_, p)| p).collect()
}

#[test]
fn plugins_decide_what_a_client_tracks() {
    let mut w = World::new("sight-track", 1);
    fake::listen();
    fake::answer(ids::PLAYER_TRACK, vec![CANCELLED]);
    w.s.join(1, 1, false);
    for _ in 0..20 {
        w.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let (a, b) = {
        let mut all: Vec<i32> = w.s.game.views.keys().copied().collect();
        all.retain(|id| *id != w.ids[0]);
        (w.ids[0], all[0])
    };
    assert!(!w.s.game.views[&a].tracks(b) && !w.s.game.views[&b].tracks(a));
    let mut asked: Vec<_> = of(ids::PLAYER_TRACK)
        .iter()
        .map(|p| (viewer(p), entity(p)))
        .filter(|(_, e)| [a, b].contains(e))
        .collect();
    asked.sort_unstable();
    let mut both = [(a, b), (b, a)];
    both.sort_unstable();
    assert_eq!(asked, both, "one question each way");
    fake::clear_answers();
    w.s.game.views.get_mut(&a).expect("view").reset();
    let lost: Vec<i32> = of(ids::PLAYER_UNTRACK).iter().map(|p| entity(p)).collect();
    assert_eq!(lost, Vec::<i32>::new(), "it never had it");
    for _ in 0..40 {
        w.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(w.s.game.views[&a].tracks(b), "allowed this time");
    fake::fired();
    w.s.game.quit(b);
    let lost = of(ids::PLAYER_UNTRACK);
    let pairs: Vec<(i32, i32)> = lost.iter().map(|p| (viewer(p), entity(p))).collect();
    assert_eq!(pairs, [(a, b)], "told once while the player still exists");
    w.tick();
    let again = of(ids::PLAYER_UNTRACK);
    assert!(again.iter().all(|p| entity(p) != b));
    assert!(hooks::listening(ids::PLAYER_TRACK));
}

#[test]
fn an_entity_that_goes_before_it_shows_is_untracked_again() {
    let mut w = World::new("sight-early", 1);
    let me = w.s.game.ent(w.ids[0]).expect("player").pos;
    fake::listen();
    let cow = w.s.game.summon("minecraft:cow", [me.x + 2.0, me.y, me.z]);
    let cow = cow.expect("a cow");
    let asked = |w: &mut World| {
        w.tick();
        of(ids::PLAYER_TRACK).iter().any(|p| entity(p) == cow)
    };
    assert!((0..5).any(|_| asked(&mut w)));
    assert!(!w.s.game.views[&w.ids[0]].tracks(cow), "not sent yet");
    w.s.game.remove_entity(cow, magnetite_entity::Gone::Discard);
    w.tick();
    let lost = of(ids::PLAYER_UNTRACK);
    let pairs: Vec<_> = lost.iter().map(|p| (viewer(p), entity(p))).collect();
    assert_eq!(pairs, [(w.ids[0], cow)]);
}

#[test]
fn an_entity_still_shows_when_another_leaves_at_the_same_time() {
    let mut w = World::new("sight-swap", 1);
    let me = w.s.game.entities.get(w.ids[0]).expect("player").pos;
    let near = [me.x + 2.0, me.y, me.z];
    let first = w.s.game.summon("minecraft:cow", near).expect("a cow");
    fake::listen();
    for _ in 0..5 {
        w.tick();
    }
    assert_eq!(w.got(0).spawned, [first]);
    w.s.game
        .remove_entity(first, magnetite_entity::Gone::Discard);
    let second = w.s.game.summon("minecraft:pig", near).expect("a pig");
    for _ in 0..5 {
        w.tick();
    }
    let got = w.got(0);
    assert_eq!((got.spawned, got.gone), (vec![second], vec![first]));
}

fn viewer(payload: &[u8]) -> i32 {
    fake::read(payload).int().expect("viewer")
}

fn entity(payload: &[u8]) -> i32 {
    let mut r = fake::read(payload);
    r.int();
    r.int().expect("entity")
}

#[test]
fn plugins_hear_about_every_chunk_a_client_gets_and_loses() {
    let mut w = World::new("sight-chunks", 1);
    fake::listen();
    let id = w.ids[0];
    for _ in 0..200 {
        w.tick();
        if of(ids::PLAYER_CHUNK).is_empty() && w.s.game.views[&id].sent_chunks().count() > 100 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let had = w.s.game.views[&id].sent_chunks().count();
    w.s.game.views.get_mut(&id).expect("view").reset();
    w.tick();
    let (mut lost, mut gained) = (0, 0);
    for p in of(ids::PLAYER_CHUNK) {
        let mut r = fake::read(&p);
        let fields = [r.int(), r.int(), r.int(), r.int()];
        assert_eq!(fields[0], Some(id));
        match fields[3] {
            Some(0) => lost += 1,
            _ => gained += 1,
        }
    }
    assert_eq!(lost, had);
    assert_eq!(gained, w.s.game.views[&id].sent_chunks().count());
}
