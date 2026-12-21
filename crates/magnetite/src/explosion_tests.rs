// In process checks of what explosions hurt and what plugins hear of them.

use super::outcome;
use crate::game::test_server::TestServer;
use crate::mob_world::tests::{of_kind, world};
use crate::plugin_events::fake;
use magnetite_block::Level as _;
use magnetite_entity::{DamageSource, Explosion, ExplosionInteraction, Vec3};
use magnetite_jvm::events as ev;
use magnetite_jvm::wire::WireReader;
use magnetite_protocol::packets::play::Explode;
use magnetite_protocol::{Decode, Packet, read_varint};
use std::cell::RefCell;
use std::rc::Rc;

fn blast(pos: Vec3, power: f32) -> Explosion {
    Explosion {
        pos,
        power,
        fire: false,
        breaks_blocks: true,
        source: None,
        direct: None,
        by_player: false,
        damage_kind: DamageSource::kind_of("minecraft:explosion"),
        interaction: ExplosionInteraction::Block,
        block: None,
    }
}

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

fn there(s: &TestServer, id: i32) -> bool {
    s.game.ent(id).is_some_and(|e| !e.removed)
}

#[test]
fn explosions_reach_crystals_vehicles_stands_and_tnt() {
    let (mut s, _, y) = world("blast-things");
    let at = Vec3::new(8.5, f64::from(y) + 40.0, 8.5);
    let side = |x: f64| at + Vec3::new(x, 0.0, 0.0);
    let crystal = spawn(&mut s, "minecraft:end_crystal", side(3.0));
    let stand = spawn(&mut s, "minecraft:armor_stand", side(-3.0));
    let boat = spawn(&mut s, "minecraft:oak_boat", at + Vec3::new(0.0, 0.0, 3.0));
    let tnt = spawn(&mut s, "minecraft:tnt", at + Vec3::new(0.0, 0.0, -3.0));
    let pig = spawn(&mut s, "minecraft:pig", side(40.0));
    s.game.explode(blast(at, 4.0));
    assert!(!there(&s, crystal), "a blast breaks a crystal");
    assert!(!there(&s, stand), "and a stand");
    assert!(!there(&s, boat), "and a boat");
    let push = s.game.ent(tnt).expect("the tnt stays").vel;
    assert!(push.z < -0.1, "the tnt flies away and not {push:?}");
    assert!(there(&s, pig) && s.game.ent(pig).is_some_and(|e| e.vel == Vec3::ZERO));
}

#[test]
fn fixtures_stay_when_mobs_may_not_grief() {
    use magnetite_command::rules::{Value, id as rule};
    let (mut s, _, y) = world("blast-grief");
    s.game
        .world
        .cmd
        .rules
        .set(rule::MOB_GRIEFING, Value::Bool(false));
    let at = Vec3::new(8.5, f64::from(y) + 40.0, 8.5);
    let stand = spawn(
        &mut s,
        "minecraft:armor_stand",
        at + Vec3::new(3.0, 0.0, 0.0),
    );
    let boat = spawn(&mut s, "minecraft:oak_boat", at + Vec3::new(0.0, 0.0, 3.0));
    let creeper = spawn(&mut s, "minecraft:creeper", at);
    let ex = Explosion {
        source: Some(creeper),
        interaction: ExplosionInteraction::Mob,
        ..blast(at, 3.0)
    };
    s.game.explode(ex);
    assert!(there(&s, stand) && there(&s, boat));
    assert!(s.game.ent(creeper).is_some_and(|e| e.is_alive()));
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
fn clients_see_smoke_at_the_blocks_an_explosion_reached() {
    let (mut s, id, _) = world("explosion-smoke");
    let at = s.game.ent(id).expect("a player").pos + Vec3::new(6.0, 0.0, 0.0);
    s.drain();
    s.game.explode(blast(at, 2.0));
    let seen: Vec<Explode> = s
        .packets(0)
        .iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            (read_varint(&mut r).ok()? == Explode::ID).then(|| Explode::decode(&mut r).ok())?
        })
        .collect();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].block_particles.len(), 2);
    assert!(seen[0].sound.is_some());
}

#[test]
fn a_blast_leaves_its_drops_in_stacks() {
    let (mut s, _, y) = world("blast-stacks");
    s.game.run_console_capture("kill @e[type=!player]");
    let fill = format!("fill 40 {} 40 46 {} 46 minecraft:dirt", y - 3, y - 1);
    s.game.run_console_capture(&fill);
    s.tick();
    let mut ex = blast(Vec3::new(43.5, f64::from(y), 43.5), 4.0);
    ex.interaction = ExplosionInteraction::Tnt;
    s.game.explode(ex);
    let left: Vec<i32> = of_kind(&mut s, "minecraft:item")
        .into_iter()
        .filter_map(|id| Some(s.game.ent(id)?.item()?.stack.count))
        .collect();
    let all: i32 = left.iter().sum();
    assert!(all > 16, "{left:?}");
    assert_eq!(
        left.len() as i32,
        all.div_euclid(16) + i32::from(all % 16 > 0)
    );
    assert!(left.iter().all(|&n| n <= 16), "{left:?}");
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
