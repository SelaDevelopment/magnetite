// In process checks of entities that plugins make before they add them.

use super::*;
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use crate::host_ops::op;
use crate::plugin_server::sub;
use crate::plugin_spawn::flag;
use crate::world_access;
use magnetite_data::dims::{END, OVERWORLD};
use magnetite_jvm::Host as _;
use magnetite_nbt::{Compound, Tag};

// Runs plugin code that no game code waits for.
fn plugin<R>(s: &mut TestServer, f: impl FnOnce(&GameHost) -> R) -> R {
    let host = s.game.host.clone();
    world_access::open(&s.game.chunks);
    let r = world_access::plugin_code(&s.game, || f(&host));
    s.game.send_gathered();
    r
}

fn make(h: &GameHost, kind: &str, at: [f64; 3]) -> i32 {
    let mut w = WireWriter::new();
    w.str(kind).double(at[0]).double(at[1]).double(at[2]);
    w.bytes(&[]).str("DEFAULT").int(flag::RANDOM | flag::KEPT);
    w.double(90.0).double(0.0);
    let out = h.call(op::MOB_SPAWN, 0, &w.finish()).expect("an entity");
    WireReader::new(&out).int().expect("an id")
}

fn kept(h: &GameHost, what: i32, id: i32, dim: u8) -> bool {
    let mut w = WireWriter::new();
    w.int(sub::KEPT).int(what).int(id);
    w.int(i32::from(dim)).str("CUSTOM");
    let out = h.call(op::SERVER, 0, &w.finish()).expect("an answer");
    WireReader::new(&out).int() == Some(1)
}

fn set(h: &GameHost, id: i32, key: &str, value: i64) {
    let mut w = WireWriter::new();
    w.int(id).str(key).int(1);
    crate::host_species::Val::Long(value).write(&mut w);
    h.call(op::MOB_STATE, 0, &w.finish()).expect("a write");
}

fn listed(h: &GameHost) -> i32 {
    let out = h.call(op::MOB_LIST, 0, &[]).expect("a list");
    WireReader::new(&out).int().expect("a count")
}

fn live<R>(s: &TestServer, id: i32, f: impl Fn(&GameEntity) -> R) -> Option<R> {
    s.game.ent(id).map(f)
}

#[test]
fn an_entity_a_plugin_makes_waits_until_it_is_added() {
    let (mut s, _, y) = crate::mob_world::tests::world("kept-join");
    let at = [6.5, f64::from(y), 6.5];
    let (id, before) = plugin(&mut s, |h| {
        let before = listed(h);
        let id = make(h, "minecraft:slime", at);
        set(h, id, "size", 4);
        assert_eq!(listed(h), before, "no list has it");
        assert!(kept(h, act::WAITS, id, 0));
        (id, before)
    });
    s.tick();
    assert!(live(&s, id, |_| ()).is_none(), "ticks leave it alone");
    plugin(&mut s, |h| {
        assert!(kept(h, act::JOIN, id, OVERWORLD));
        assert!(!kept(h, act::JOIN, id, OVERWORLD), "only once");
        assert_eq!(listed(h), before + 1);
    });
    let size = live(&s, id, |e| e.mob().expect("a mob").x.size);
    assert_eq!(size, Some(4), "it keeps what the plugin set");
    let why = live(&s, id, |e| e.birth.reason);
    assert_eq!(why, Some(SpawnReason::Custom));
}

#[test]
fn riders_join_with_what_they_ride_in_the_world_the_plugin_names() {
    let (mut s, _, y) = crate::mob_world::tests::world("kept-riders");
    let at = [6.5, f64::from(y), 6.5];
    let (cart, pig) = plugin(&mut s, |h| {
        let cart = make(h, "minecraft:minecart", at);
        let pig = make(h, "minecraft:pig", at);
        set(h, cart, "ride", i64::from(pig));
        assert!(kept(h, act::JOIN, cart, END));
        assert!(!kept(h, act::WAITS, pig, 0), "the rider came along");
        (cart, pig)
    });
    assert_eq!(
        live(&s, cart, |e| (e.dim, e.passengers.clone())),
        Some((END, vec![pig]))
    );
    assert_eq!(
        live(&s, pig, |e| (e.dim, e.vehicle)),
        Some((END, Some(cart)))
    );
}

#[test]
fn a_thrown_away_entity_leaves_nothing_behind() {
    let (mut s, _, y) = crate::mob_world::tests::world("kept-forget");
    let at = [6.5, f64::from(y), 6.5];
    plugin(&mut s, |h| {
        let id = make(h, "minecraft:pig", at);
        assert!(kept(h, act::FORGET, id, 0));
        assert!(!kept(h, act::JOIN, id, 0));
        let ops = h.ops.lock();
        assert!(ops.kept.is_empty() && ops.asking.is_empty() && ops.pending.is_empty());
    });
}

fn saved(h: &GameHost, id: i32) -> Compound {
    let mut w = WireWriter::new();
    w.int(id).int(0);
    let out = h.call(op::MOB_DATA, 0, &w.finish()).expect("data");
    let mut r = WireReader::new(&out);
    assert_eq!(r.str(), Some("minecraft:pig"));
    match magnetite_nbt::read_network(&mut r.bytes().expect("bytes")) {
        Ok(Some(Tag::Compound(c))) => c,
        other => panic!("no compound {other:?}"),
    }
}

fn tagged(h: &GameHost, id: i32, name: &str) {
    let mut w = WireWriter::new();
    w.int(id).int(crate::plugin_entity::sub::TAG_ADD).str(name);
    h.call(op::ENTITY, 0, &w.finish()).expect("a tag");
}

#[test]
fn a_waiting_entity_shows_its_data_with_riders_and_stays_out() {
    let (mut s, _, y) = crate::mob_world::tests::world("kept-data");
    let at = [6.5, f64::from(y), 6.5];
    plugin(&mut s, |h| {
        let (below, above) = (make(h, "minecraft:pig", at), make(h, "minecraft:pig", at));
        set(h, below, "ride", i64::from(above));
        tagged(h, above, "made");
        let tag = saved(h, below);
        let riders = match tag.get("Passengers") {
            Some(Tag::List(list)) => list.clone(),
            _ => Vec::new(),
        };
        let names = riders[0].as_compound().and_then(|c| c.get("Tags")).cloned();
        assert_eq!(names, Some(Tag::List(vec![Tag::from("made")])));
        assert!(kept(h, act::WAITS, below, 0), "asking adds nothing");
    });
}

#[test]
fn a_change_that_asks_plugins_leaves_the_queue_open() {
    let (mut s, _, y) = crate::mob_world::tests::world("kept-asks");
    let at = [6.5, f64::from(y), 6.5];
    plugin(&mut s, |h| {
        let id = make(h, "minecraft:pig", at);
        let seen = h.change_queued(id, |_, _| {
            let ops = h.ops.lock();
            ops.waits_for(id) && !ops.ready()
        });
        assert_eq!(seen, Some(true));
        assert!(kept(h, act::JOIN, id, OVERWORLD));
    });
}

fn glow(h: &GameHost, id: i32) -> bool {
    let mut w = WireWriter::new();
    w.int(id).int(crate::plugin_entity::sub::EFFECT_ADD);
    w.str("minecraft:glowing").int(0).int(300).int(6);
    let out = h.call(op::ENTITY, 0, &w.finish()).expect("an effect");
    WireReader::new(&out).int() == Some(1)
}

#[test]
fn a_waiting_entity_takes_effects_and_leads_at_once() {
    let (mut s, _, y) = crate::mob_world::tests::world("kept-effect");
    let at = [6.5, f64::from(y), 6.5];
    let holder = s.game.summon("minecraft:pig", at).expect("a holder");
    let id = plugin(&mut s, |h| {
        let id = make(h, "minecraft:cow", at);
        assert!(glow(h, id));
        let mut w = WireWriter::new();
        w.int(id)
            .int(crate::plugin_entity_api::action::LEASH)
            .int(1);
        w.long(i64::from(holder)).bytes(&[]);
        h.call(crate::plugin_entity_api::ACT, 0, &w.finish())
            .expect("a lead");
        let has = h.change_queued(id, |_, e| {
            (e.mob_effects.len(), e.leash, e.leash_save.is_some())
        });
        assert_eq!(has, Some((1, Some(holder), true)));
        assert!(kept(h, act::JOIN, id, OVERWORLD));
        id
    });
    let there = live(&s, id, |e| (e.mob_effects.len(), e.leash));
    assert_eq!(there, Some((1, Some(holder))));
}

#[test]
fn a_world_takes_no_second_entity_with_a_uuid() {
    let (mut s, _, y) = crate::mob_world::tests::world("kept-twin");
    let at = [6.5, f64::from(y), 6.5];
    let first = s.game.summon("minecraft:pig", at).expect("a pig");
    let uuid = live(&s, first, |e| e.uuid).expect("a uuid");
    plugin(&mut s, |h| {
        let id = make(h, "minecraft:pig", at);
        h.change_queued(id, |_, e| {
            e.uuid = uuid;
            e.birth.told = Some(SpawnReason::Custom);
        });
        assert!(!kept(h, act::JOIN, id, OVERWORLD), "it stays out");
        assert!(kept(h, act::WAITS, id, 0));
        assert!(kept(h, act::JOIN, id, END), "another world takes it");
    });
}

// Makes an entity again from what another one saves with its uuid.
fn again(h: &GameHost, of: i32, at: [f64; 3]) -> i32 {
    let mut tag = saved(h, of);
    tag.shift_remove("Pos");
    let mut w = WireWriter::new();
    w.str("minecraft:pig")
        .double(at[0])
        .double(at[1])
        .double(at[2]);
    let mut bytes = Vec::new();
    magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(tag)));
    w.bytes(&bytes);
    w.str("DEFAULT").int(flag::KEPT | flag::SAVED);
    let out = h.call(op::MOB_SPAWN, 0, &w.finish()).expect("a copy");
    WireReader::new(&out).int().expect("an id")
}

#[test]
fn a_copy_keeps_the_saved_reason_and_locks_out_its_original() {
    let (mut s, _, y) = crate::mob_world::tests::world("kept-copy");
    let at = [6.5, f64::from(y), 6.5];
    let copy = plugin(&mut s, |h| {
        let id = make(h, "minecraft:pig", at);
        let copy = again(h, id, at);
        assert!(kept(h, act::JOIN, copy, OVERWORLD));
        assert!(!kept(h, act::JOIN, id, OVERWORLD), "its copy came first");
        copy
    });
    // An animal without a saved reason counts as natural.
    let reason = live(&s, copy, |e| e.birth.reason);
    assert_eq!(reason, Some(SpawnReason::Natural));
}

#[test]
fn plugins_see_where_the_head_of_a_mob_turns() {
    let (mut s, _, y) = crate::mob_world::tests::world("kept-head");
    let at = [6.5, f64::from(y), 6.5];
    let id = s.game.summon("minecraft:pig", at).expect("a pig");
    let e = s.game.entities.get_mut(id).expect("a pig");
    (e.yaw, e.head_yaw) = (10.0, 40.0);
    assert_eq!(crate::host_mobs::MobRec::of(e).rot[0], 40.0);
}

fn hurt(h: &GameHost, id: i32, amount: f64, attacker: i32, kill: bool) {
    let mut w = WireWriter::new();
    w.int(id).int(crate::plugin_entity::sub::DAMAGE);
    w.double(amount).int(attacker).str("minecraft:generic");
    w.int(i32::from(kill));
    h.call(op::ENTITY, 0, &w.finish()).expect("damage");
}

fn action(h: &GameHost, id: i32, name: &str) -> Result<i64, i32> {
    let mut w = WireWriter::new();
    w.int(id).str(name);
    Val::None.write(&mut w);
    let out = h.call(op::MOB_ACTION, 0, &w.finish())?;
    match Val::read(&mut WireReader::new(&out)) {
        Some(Val::Long(v)) => Ok(v),
        _ => Ok(0),
    }
}

fn deed(h: &GameHost, id: i32, kind: i32, args: &[i64]) {
    let mut w = WireWriter::new();
    w.int(id).int(kind).int(args.len() as i32);
    for a in args {
        w.long(*a);
    }
    w.bytes(b"CUSTOM");
    h.call(crate::plugin_entity_api::ACT, 0, &w.finish())
        .expect("a deed");
}

fn health(h: &GameHost, id: i32) -> Option<f32> {
    h.change_queued(id, |_, e| e.mob().map(|m| m.health))
        .flatten()
}

fn no_trace(s: &TestServer, id: i32) -> bool {
    // Safe because the test owns the server and no stage runs now.
    let listed = s
        .game
        .chunks
        .iter()
        .any(|(_, c)| unsafe { c.get() }.entities.contains(&id));
    let ops = s.game.host.ops.lock();
    !listed && ops.visiting.is_empty() && !s.game.trackers.contains_key(&id)
}

#[test]
fn a_waiting_entity_is_hurt_healed_pushed_and_killed_at_once() {
    use crate::plugin_player::act as deeds;
    let (mut s, _, y) = crate::mob_world::tests::world("kept-hurt");
    let at = [6.5, f64::from(y), 6.5];
    let id = plugin(&mut s, |h| {
        let id = make(h, "minecraft:cow", at);
        hurt(h, id, 4.0, -1, false);
        assert_eq!(health(h, id), Some(6.0));
        deed(h, id, deeds::HEAL, &[2f64.to_bits() as i64]);
        assert_eq!(health(h, id), Some(8.0));
        let push = [1f64, 1.0, 0.0].map(|v| v.to_bits() as i64);
        deed(h, id, deeds::KNOCKBACK, &push);
        let speed = h.change_queued(id, |_, e| e.vel.length());
        assert!(speed.is_some_and(|v| v > 0.1));
        for kind in [deeds::SWING, deeds::HURT_ANIMATION, deeds::ENTITY_EVENT] {
            deed(h, id, kind, &[2]);
        }
        assert!(kept(h, act::WAITS, id, 0), "it still waits");
        id
    });
    assert!(live(&s, id, |_| ()).is_none() && no_trace(&s, id));
    s.tick();
    plugin(&mut s, |h| {
        hurt(h, id, 0.0, -1, true);
        assert_eq!(health(h, id), Some(0.0));
        assert!(kept(h, act::JOIN, id, OVERWORLD));
    });
    assert_eq!(live(&s, id, |e| e.is_alive()), Some(false));
}

#[test]
fn a_waiting_entity_attacks_and_is_attacked() {
    use crate::plugin_player::act::ATTACK;
    let (mut s, _, y) = crate::mob_world::tests::world("kept-fight");
    let at = [6.5, f64::from(y), 6.5];
    let cow = s.game.summon("minecraft:cow", at).expect("a cow");
    let there = s.game.summon("minecraft:zombie", at).expect("a zombie");
    plugin(&mut s, |h| {
        let zombie = make(h, "minecraft:zombie", at);
        let pig = make(h, "minecraft:pig", at);
        deed(h, zombie, ATTACK, &[i64::from(cow)]);
        deed(h, there, ATTACK, &[i64::from(pig)]);
        assert!(health(h, pig).is_some_and(|v| v < 10.0));
        assert!(kept(h, act::WAITS, zombie, 0) && kept(h, act::WAITS, pig, 0));
    });
    let left = live(&s, cow, |e| e.mob().map(|m| m.health)).flatten();
    assert!(left.is_some_and(|v| v < 10.0));
}

#[test]
fn a_waiting_villager_turns_into_a_zombie_that_is_in_the_world() {
    let (mut s, _, y) = crate::mob_world::tests::world("kept-zombify");
    let at = [6.5, f64::from(y), 6.5];
    let (villager, rider, zombie) = plugin(&mut s, |h| {
        let villager = make(h, "minecraft:villager", at);
        let rider = make(h, "minecraft:chicken", at);
        set(h, villager, "ride", i64::from(rider));
        tagged(h, villager, "made");
        let zombie = action(h, villager, "zombify").expect("a zombie") as i32;
        assert!(!kept(h, act::WAITS, villager, 0), "the villager is gone");
        assert!(!kept(h, act::JOIN, villager, OVERWORLD));
        assert!(kept(h, act::WAITS, rider, 0));
        assert_eq!(action(h, zombie, "zombify"), Err(-1));
        (villager, rider, zombie)
    });
    let kind = live(&s, zombie, |e| (e.kind.name, e.dim));
    assert_eq!(kind, Some(("minecraft:zombie_villager", OVERWORLD)));
    let uuid = live(&s, zombie, |e| e.uuid).expect("a uuid");
    assert_eq!(s.game.world.cmd.tags_of(&uuid), ["made"]);
    assert!(live(&s, villager, |_| ()).is_none() && no_trace(&s, villager));
    plugin(&mut s, |h| assert!(kept(h, act::JOIN, rider, OVERWORLD)));
    assert_eq!(live(&s, rider, |e| e.vehicle), Some(Some(zombie)));
    s.tick();
}

#[test]
fn an_action_happens_in_the_world_of_its_entity() {
    let (mut s, _, y) = crate::mob_world::tests::world("kept-world");
    let at = [6.5, f64::from(y), 6.5];
    let kind = "minecraft:villager";
    let there = s.game.with_dim(END, |g| g.summon(kind, at)).flatten();
    let there = there.expect("a villager");
    let made = plugin(&mut s, |h| {
        let mut w = WireWriter::new();
        w.str(kind).double(at[0]).double(at[1]).double(at[2]);
        w.bytes(&[]).str("DEFAULT").int(flag::KEPT);
        let out = h.call(op::MOB_SPAWN, i32::from(END), &w.finish());
        let id = WireReader::new(&out.expect("a villager")).int();
        [there, id.expect("an id")].map(|id| action(h, id, "zombify").expect("a zombie") as i32)
    });
    assert_eq!(made.map(|id| live(&s, id, |e| e.dim)), [Some(END); 2]);
    // What a killed mob leaves stays with it too.
    let cart = "minecraft:chest_minecart";
    let cart = s.game.with_dim(END, |g| g.summon(cart, at)).flatten();
    let cart = cart.expect("a cart");
    let next = s.game.entities.reserve_id();
    plugin(&mut s, |h| hurt(h, cart, 100.0, -1, false));
    let mut drops = s.game.entities.ids();
    drops.retain(|id| *id > next);
    assert!(!drops.is_empty());
    assert!(drops.iter().all(|id| s.game.dim_of(*id) == END));
}

#[test]
fn plugins_may_work_on_a_waiting_entity_while_an_action_runs_on_it() {
    let (mut s, _, y) = crate::mob_world::tests::world("kept-nested");
    let at = [6.5, f64::from(y), 6.5];
    // Runs calls the way an event about the action does.
    fn during(h: &GameHost, id: i32, f: impl FnOnce(&GameHost)) {
        let ran = world_access::game_mut(|g| {
            g.visiting(&[id], |g| {
                assert!(g.ent(id).is_some());
                f(h);
            });
        });
        assert!(ran.is_some());
        h.settle();
    }
    plugin(&mut s, |h| {
        let id = make(h, "minecraft:cow", at);
        let before = listed(h);
        during(h, id, |h| {
            assert_eq!(listed(h), before, "no list has it");
            assert!(kept(h, act::WAITS, id, 0));
            hurt(h, id, 3.0, -1, false);
            set(h, id, "silent", 1);
        });
        assert_eq!(health(h, id), Some(7.0), "the damage follows");
        during(h, id, |h| assert!(kept(h, act::JOIN, id, END)));
        assert!(!kept(h, act::WAITS, id, 0));
        let lost = make(h, "minecraft:cow", at);
        during(h, lost, |h| {
            let mut w = WireWriter::new();
            w.int(lost).int(crate::host_mobs::write::REMOVE);
            h.call(op::MOB_WRITE, 0, &w.finish()).expect("a removal");
        });
        assert!(!kept(h, act::JOIN, lost, OVERWORLD), "it is gone");
        let forgot = make(h, "minecraft:cow", at);
        during(h, forgot, |h| assert!(kept(h, act::FORGET, forgot, 0)));
        assert!(!kept(h, act::WAITS, forgot, 0));
        let ops = h.ops.lock();
        assert!(ops.kept.is_empty() && ops.visiting.is_empty() && ops.pending.is_empty());
        drop(ops);
        let joined = world_access::game(|g| g.ent(id).map(|e| (e.dim, e.birth.reason)));
        assert_eq!(joined, Some(Some((END, SpawnReason::Custom))));
    });
}

#[test]
fn a_failed_action_gives_the_entity_back() {
    let (mut s, _, y) = crate::mob_world::tests::world("kept-panic");
    let at = [6.5, f64::from(y), 6.5];
    let id = plugin(&mut s, |h| {
        let id = make(h, "minecraft:cow", at);
        assert_eq!(action(h, id, "no such action"), Err(-1));
        assert_eq!(action(h, id, "zombify"), Err(-1));
        assert!(kept(h, act::WAITS, id, 0));
        id
    });
    let g = std::panic::AssertUnwindSafe(&mut s.game);
    let fell = std::panic::catch_unwind(move || {
        let g = g;
        g.0.visiting(&[id], |_| panic!("on purpose"));
    });
    assert!(fell.is_err());
    assert!(live(&s, id, |_| ()).is_none() && no_trace(&s, id));
    plugin(&mut s, |h| assert!(kept(h, act::JOIN, id, OVERWORLD)));
    assert!(live(&s, id, |_| ()).is_some());
}
