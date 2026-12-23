// In process checks of deaths that listeners change.

use super::*;
use crate::game::test_server::TestServer;
use crate::host::field;
use crate::plugin_events::fake;
use crate::{survival, world_access};
use magnetite_inventory::stack::item_id;
use magnetite_jvm::Host as _;
use magnetite_protocol::Encode;

const SAVE: u8 = 1;
const KEEP_LEVEL: u8 = 4;

// What a test listener leaves of a death.
#[derive(Clone, Default)]
struct Answer {
    flags: u8,
    revive: f64,
    drops: Vec<ItemStack>,
    life: [i32; 3],
    kept: Vec<i32>,
    extra: Vec<ItemStack>,
}

fn put_items(w: &mut WireWriter, items: &[ItemStack]) {
    w.int(items.len() as i32);
    for i in items {
        item(w, i);
    }
}

impl Answer {
    fn bytes(&self, player: bool) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.double(self.revive).int(0).str("").int(-1);
        w.double(1.0);
        w.double(1.0);
        w.int(0);
        put_items(&mut w, &self.drops);
        if player {
            w.str("").str("");
            for v in self.life {
                w.int(v);
            }
            w.int(self.kept.len() as i32);
            for &slot in &self.kept {
                w.int(slot);
            }
            put_items(&mut w, &self.extra);
        }
        let mut out = vec![self.flags];
        out.extend(w.finish());
        out
    }
}

fn server(name: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    s.tick();
    let id = *s.game.views.keys().next().expect("player");
    (s, id)
}

fn set(s: &mut TestServer, id: i32, what: usize, value: i64) {
    let host = s.game.host.clone();
    world_access::open(&s.game.chunks);
    world_access::plugin_code(&s.game, || host.set_player_state(id, what as i32, value));
    s.game.send_gathered();
}

fn no_health(s: &mut TestServer, id: i32) {
    set(s, id, field::HEALTH, 0f64.to_bits() as i64);
}

fn give(s: &mut TestServer, id: i32, slot: i32, stack: &ItemStack) {
    let host = s.game.host.clone();
    let mut bytes = Vec::new();
    stack.encode(&mut bytes);
    world_access::open(&s.game.chunks);
    world_access::plugin_code(&s.game, || host.inventory_write(id, 0, slot, &bytes));
}

fn slots(s: &mut TestServer, id: i32) -> Vec<(usize, ItemStack)> {
    let e = s.game.entities.get(id).expect("player");
    let slots = &e.player().expect("player").inventory.slots;
    let full = slots.iter().cloned().enumerate();
    full.filter(|(_, s)| !s.is_empty()).collect()
}

fn items() -> [ItemStack; 3] {
    ["stone", "dirt", "apple"].map(|n| ItemStack::new(item_id(&format!("minecraft:{n}")), 2))
}

#[test]
fn a_listener_saves_a_player() {
    let (mut s, id) = server("death-saved");
    let [stone, ..] = items();
    give(&mut s, id, 4, &stone);
    let saved = Answer {
        flags: SAVE,
        revive: 7.0,
        ..Default::default()
    };
    fake::answer(ev::PLAYER_DEATH, move |_| saved.bytes(true));
    no_health(&mut s, id);
    let e = s.game.entities.get_mut(id).expect("player");
    assert!(!e.dead);
    assert_eq!(survival::state(e).map(|st| st.health), Some(7.0));
    assert_eq!(slots(&mut s, id), [(4, stone)]);
}

#[test]
fn a_dead_player_keeps_chosen_items_and_starts_with_chosen_levels() {
    let (mut s, id) = server("death-kept");
    let [stone, dirt, apple] = items();
    give(&mut s, id, 4, &stone);
    give(&mut s, id, 5, &dirt);
    let chosen = Answer {
        revive: 20.0,
        life: [3, 5, 80],
        kept: vec![5],
        extra: vec![apple.clone()],
        ..Default::default()
    };
    fake::answer(ev::PLAYER_DEATH, move |_| chosen.bytes(true));
    no_health(&mut s, id);
    assert!(s.game.entities.get(id).expect("player").dead);
    assert_eq!(slots(&mut s, id), [(0, apple), (5, dirt)]);
    survival::respawn_player(&mut s.game, id);
    let e = s.game.entities.get_mut(id).expect("player");
    let st = survival::state(e).expect("state");
    assert_eq!((st.xp_level, st.xp_total), (5, 83));
    assert!(st.xp_progress > 0.0);
}

#[test]
fn a_dead_player_can_keep_the_level_alone() {
    let (mut s, id) = server("death-level");
    let [stone, ..] = items();
    give(&mut s, id, 4, &stone);
    set(&mut s, id, field::LEVEL, 9);
    let chosen = Answer {
        flags: KEEP_LEVEL,
        revive: 20.0,
        ..Default::default()
    };
    fake::answer(ev::PLAYER_DEATH, move |_| chosen.bytes(true));
    no_health(&mut s, id);
    assert!(slots(&mut s, id).is_empty());
    survival::respawn_player(&mut s.game, id);
    let e = s.game.entities.get_mut(id).expect("player");
    assert_eq!(survival::state(e).map(|st| st.xp_level), Some(9));
}

#[test]
fn a_listener_saves_a_mob_or_changes_its_drops() {
    crate::plugin_events::hook_hurts();
    let (mut s, _) = server("death-mob");
    let at = s.game.spawn;
    let nbt = magnetite_nbt::Compound::new();
    let mut pig = || s.game.cmd_summon_with("minecraft:pig", at, &nbt);
    let (first, second) = (pig().expect("pig"), pig().expect("pig"));
    let [stone, ..] = items();
    let drops = vec![stone.clone()];
    fake::answer(ev::ENTITY_DEATH, move |payload| {
        let id = WireReader::new(payload).int();
        let answer = Answer {
            flags: if id == Some(first) { SAVE } else { 0 },
            revive: 3.0,
            drops: drops.clone(),
            ..Default::default()
        };
        answer.bytes(false)
    });
    for id in [first, second] {
        let mut fx = Vec::new();
        let e = s.game.entities.get_mut(id).expect("pig");
        e.kill(1, &mut fx);
        s.game.apply_effects(fx);
    }
    let mut health = |id| s.game.entities.get(id).and_then(|e| Some(e.mob()?.health));
    assert_eq!((health(first), health(second)), (Some(3.0), Some(0.0)));
    let ids = s.game.entities.ids();
    let found = ids
        .into_iter()
        .filter_map(|id| Some(s.game.entities.get(id)?.item()?.stack.clone()));
    assert_eq!(found.collect::<Vec<_>>(), [stone]);
}

#[test]
fn a_listener_saves_an_armor_stand() {
    crate::plugin_events::hook_hurts();
    let (mut s, _) = server("death-stand");
    let at = s.game.spawn;
    let nbt = magnetite_nbt::Compound::new();
    let made = s.game.cmd_summon_with("minecraft:armor_stand", at, &nbt);
    let id = made.expect("stand");
    let saved = Answer {
        flags: SAVE,
        revive: 20.0,
        ..Default::default()
    };
    fake::answer(ev::ENTITY_DEATH, move |_| saved.bytes(false));
    let mut fx = Vec::new();
    let e = s.game.entities.get_mut(id).expect("stand");
    e.kill(1, &mut fx);
    assert!(!e.removed);
    assert!(fx.is_empty());
}

#[test]
fn a_mob_without_health_dies_without_a_hit() {
    use crate::host_mobs::MobWrite;
    crate::plugin_events::hook_hurts();
    let (mut s, _) = server("death-mob-health");
    let at = s.game.spawn;
    let nbt = magnetite_nbt::Compound::new();
    let mut pig = || s.game.cmd_summon_with("minecraft:pig", at, &nbt);
    let id = pig().expect("pig");
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = asked.clone();
    fake::answer(ev::MOB_DAMAGE, |_| panic!("nobody hit the pig"));
    fake::answer(ev::ENTITY_DEATH, move |_| {
        count.set(count.get() + 1);
        Vec::new()
    });
    s.game.apply_mob_write(id, MobWrite::Health(0.0));
    s.game.apply_mob_write(id, MobWrite::Health(0.0));
    assert_eq!(asked.get(), 1);
    let e = s.game.entities.get(id).expect("pig");
    assert_eq!(e.mob().map(|m| m.health), Some(0.0));
}

#[test]
fn a_plugin_ends_a_life_without_a_hit() {
    crate::plugin_events::hook_hurts();
    let (mut s, player) = server("death-named");
    let at = s.game.spawn;
    let nbt = magnetite_nbt::Compound::new();
    let mut make = |kind| s.game.cmd_summon_with(kind, at, &nbt).expect("a victim");
    let (pig, stand) = (make("minecraft:pig"), make("minecraft:armor_stand"));
    let dead = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = dead.clone();
    fake::answer(ev::MOB_DAMAGE, |_| panic!("nobody was hit"));
    fake::answer(ev::ENTITY_DEATH, move |payload| {
        seen.borrow_mut().extend(WireReader::new(payload).int());
        Vec::new()
    });
    for id in [pig, stand, player] {
        let mut w = WireWriter::new();
        w.int(id).int(crate::plugin_entity::sub::DAMAGE).double(0.0);
        w.int(pig).str("minecraft:magic").int(1);
        let host = s.game.host.clone();
        world_access::open(&s.game.chunks);
        world_access::plugin_code(&s.game, || {
            let bytes = w.finish();
            let mut out = WireWriter::new();
            host.plugin_entity(&mut WireReader::new(&bytes), &mut out)
                .expect("an answer");
            host.settle();
        });
        s.game.send_gathered();
    }
    assert_eq!(*dead.borrow(), [pig, stand]);
    assert!(s.game.entities.get(player).expect("a player").dead);
}

#[test]
fn a_plugin_names_the_cause_and_the_dealer_of_its_damage() {
    crate::plugin_events::hook_hurts();
    let (mut s, player) = server("death-cause");
    let at = s.game.spawn;
    let nbt = magnetite_nbt::Compound::new();
    let mut make = |kind| s.game.cmd_summon_with(kind, at, &nbt).expect("an entity");
    let (pig, arrow) = (make("minecraft:pig"), make("minecraft:arrow"));
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let heard = seen.clone();
    fake::answer(ev::MOB_DAMAGE, move |payload| {
        let mut r = WireReader::new(payload);
        let skip = |r: &mut WireReader<'_>, doubles: usize| {
            for _ in 0..doubles {
                r.double();
            }
        };
        r.int();
        r.str();
        r.long();
        r.long();
        skip(&mut r, 4);
        let mut dealer = || {
            let id = r.int().expect("a dealer");
            r.str();
            skip(&mut r, 3);
            id
        };
        let who = [dealer(), dealer()];
        r.str();
        r.int();
        r.str();
        skip(&mut r, 3);
        let cause = r.str().expect("a cause").to_owned();
        heard.borrow_mut().push((who, cause));
        Vec::new()
    });
    let hits = [("", -1), ("LIGHTNING", arrow), ("NO_CAUSE", player)];
    for (stronger, (cause, direct)) in hits.into_iter().enumerate() {
        let mut w = WireWriter::new();
        w.int(pig).int(crate::plugin_entity::sub::DAMAGE);
        w.double(1.0 + stronger as f64);
        w.int(player).str("minecraft:out_of_world").int(0);
        w.str(cause).int(direct);
        let host = s.game.host.clone();
        world_access::open(&s.game.chunks);
        world_access::plugin_code(&s.game, || {
            let bytes = w.finish();
            let mut out = WireWriter::new();
            host.plugin_entity(&mut WireReader::new(&bytes), &mut out)
                .expect("an answer");
            host.settle();
        });
        s.game.send_gathered();
    }
    let plain = ([player, player], String::new());
    let shot = ([player, arrow], "LIGHTNING".to_owned());
    assert_eq!(*seen.borrow(), [plain.clone(), shot, plain]);
}

#[test]
fn the_sound_and_the_gear_wait_for_the_listeners() {
    crate::plugin_events::hook_hurts();
    let (mut s, _) = server("death-sound");
    let at = s.game.spawn;
    let nbt = magnetite_nbt::Compound::new();
    let id = s.game.cmd_summon_with("minecraft:pig", at, &nbt);
    let id = id.expect("pig");
    let saddle = ItemStack::new(item_id("minecraft:saddle"), 1);
    let e = s.game.entities.get_mut(id).expect("pig");
    e.hold(7, saddle.clone());
    let seen = saddle.clone();
    fake::answer(ev::ENTITY_DEATH, move |payload| {
        let worn = world_access::entity(id, |_, e| e.equipment(7)).flatten();
        assert!(worn.is_none_or(|w| w == seen));
        assert!(payload.len() > 40);
        let answer = Answer {
            revive: 10.0,
            ..Default::default()
        };
        answer.bytes(false)
    });
    let mut fx = Vec::new();
    let e = s.game.entities.get_mut(id).expect("pig");
    e.kill(1, &mut fx);
    let sounds =
        |f: &&magnetite_entity::Effect| matches!(f, magnetite_entity::Effect::Sound { .. });
    assert_eq!(
        fx.iter().filter(sounds).count(),
        0,
        "a listener took the sound"
    );
    assert!(e.equipment(7).is_empty());
}
