// In process checks of what explosions hurt and what plugins hear of them.

use super::outcome;
use crate::game::test_server::TestServer;
use crate::mob_world::tests::world;
use crate::plugin_events::fake;
use magnetite_block::Level as _;
use magnetite_entity::Vec3;
use magnetite_jvm::events as ev;
use magnetite_jvm::wire::WireReader;
use std::cell::RefCell;
use std::rc::Rc;

/// What plugins heard of one explosion.
#[derive(Debug, Clone, PartialEq)]
struct Heard {
    bomb: i32,
    kind: String,
    blocks: usize,
    result: i32,
}

// Listens to explosions and answers with a flag.
fn listen(flag: u8) -> Rc<RefCell<Vec<Heard>>> {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let into = Rc::clone(&heard);
    fake::answer(ev::EXPLODE, move |payload| {
        let mut r = WireReader::new(payload);
        r.int();
        let (bomb, kind) = (r.int().unwrap(), r.str().unwrap().to_owned());
        for _ in 0..4 {
            r.double();
        }
        r.int();
        r.double();
        let blocks = r.int().unwrap() as usize;
        for _ in 0..blocks * 3 + 1 {
            r.int();
        }
        let result = r.int().unwrap();
        into.borrow_mut().push(Heard {
            bomb,
            kind,
            blocks,
            result,
        });
        vec![flag]
    });
    heard
}

fn spawn(s: &mut TestServer, kind: &str, at: Vec3) -> i32 {
    let id = s.game.summon(kind, at.to_array()).expect("entity");
    s.game.entities.get_mut(id).expect("entity").vel = Vec3::ZERO;
    id
}

#[test]
fn plugins_hear_the_tnt_and_not_the_player_who_lit_it() {
    let (mut s, pid, y) = world("blast-tnt");
    let floor = [8, y - 1, 8];
    let before = s.game.with_level(|l| l.block(floor));
    let tnt = spawn(&mut s, "minecraft:tnt", Vec3::new(8.5, f64::from(y), 8.5));
    let pig = spawn(&mut s, "minecraft:pig", Vec3::new(11.5, f64::from(y), 8.5));
    let t = s.game.entities.get_mut(tnt).and_then(|e| e.thing_mut());
    let t = t.expect("the tnt");
    (t.owner, t.owner_is_player) = (Some(pid), true);
    // The pig waits next to the tnt.
    let m = s.game.entities.get_mut(pig).and_then(|e| e.mob_mut());
    m.expect("the pig").x.no_ai = true;
    // The blocks stay but the pig was hurt before.
    let heard = listen(ev::CANCELLED);
    for _ in 0..100 {
        s.tick();
    }
    fake::forget();
    let heard = heard.borrow();
    assert_eq!(heard.len(), 1, "{heard:?}");
    let h = &heard[0];
    assert_eq!((h.bomb, h.kind.as_str()), (tnt, "minecraft:tnt"));
    assert_eq!(h.result, outcome::DESTROY);
    assert!(h.blocks > 0);
    assert_eq!(s.game.with_level(|l| l.block(floor)), before);
    assert!(
        s.game
            .ent(pig)
            .is_none_or(|e| !e.is_alive() || e.mob().is_some_and(|m| m.health < m.max_health)),
        "the pig felt it"
    );
}

#[test]
fn plugins_hear_wind_charges() {
    let (mut s, pid, y) = world("blast-wind");
    let charge = spawn(
        &mut s,
        "minecraft:wind_charge",
        Vec3::new(8.5, f64::from(y) + 0.5, 8.5),
    );
    let burst = crate::wind::Burst {
        pos: Vec3::new(8.5, f64::from(y) + 0.5, 8.5),
        source: charge,
        owner: Some(pid),
        breeze: false,
        size: None,
        custom: None,
    };
    let button = [9, y, 8];
    let lever = magnetite_data::blocks::default_state("stone_button").expect("button");
    let lever = magnetite_block::state::with(lever, "face", "floor");
    let set = |s: &mut TestServer| {
        s.game.with_level(|l| {
            magnetite_block::set_block(l, button, lever, magnetite_block::flags::ALL);
        });
    };
    let pressed = |s: &mut TestServer| {
        let now = s.game.with_level(|l| l.block(button));
        magnetite_block::state::prop(now, "powered") == Some("true")
    };
    set(&mut s);
    let heard = listen(ev::CANCELLED);
    s.game.wind_burst(burst.clone());
    assert!(!pressed(&mut s), "a cancelled burst triggers nothing");
    fake::forget();
    {
        let heard = heard.borrow();
        assert_eq!(heard.len(), 1);
        assert_eq!(heard[0].bomb, charge);
        assert_eq!(heard[0].result, outcome::TRIGGER);
    }
    s.game.wind_burst(burst);
    assert!(pressed(&mut s));
}

#[test]
fn plugins_may_refuse_the_push_of_a_wind_charge() {
    use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
    let (mut s, pid, y) = world("wind-push");
    let pos = Vec3::new(8.5, f64::from(y), 8.5);
    let pig = spawn(&mut s, "minecraft:pig", pos + Vec3::new(1.0, 0.0, 0.0));
    let burst = crate::wind::Burst {
        pos,
        source: -1,
        owner: Some(pid),
        breeze: false,
        size: None,
        custom: None,
    };
    let speed = |s: &TestServer| s.game.ent(pig).expect("the pig").vel;
    let was = speed(&s);
    fake::listen();
    fake::fired();
    fake::answer(ids::KNOCKBACK, vec![CANCELLED]);
    s.game.wind_burst(burst.clone());
    fake::clear_answers();
    assert!(fake::fired().iter().any(|f| f.0 == ids::KNOCKBACK));
    assert_eq!(speed(&s), was);
    s.game.wind_burst(burst);
    assert!(speed(&s).x > was.x);
}
