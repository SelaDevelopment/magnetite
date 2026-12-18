// Entities go through portals while plugins listen.

use super::*;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{beside, put, server};
use magnetite_block::Level;
use magnetite_data::dims::{END, NETHER, OVERWORLD};
use magnetite_entity::plugin_hooks::{CANCELLED, fake};

// Reasons of the portals plugins saw being built.
fn built(fired: &[(u16, Vec<u8>)]) -> Vec<String> {
    let of = |f: &&(u16, Vec<u8>)| f.0 == ids::WORLD_CHANGE;
    let reason = |f: &(u16, Vec<u8>)| {
        let mut r = fake::read(&f.1);
        (r.int() == Some(1)).then(|| r.str()).flatten()
    };
    fired.iter().filter(of).filter_map(reason).collect()
}

const ORDER: [u16; 5] = [
    ids::PORTAL_ENTER,
    ids::PORTAL_READY,
    ids::PORTAL_TRAVEL,
    ids::GATEWAY_TRAVEL,
    ids::PORTAL_EXIT,
];

struct World {
    s: TestServer,
    /// Reasons of the portals built in the last step.
    built: Vec<String>,
    cow: i32,
    at: [i32; 3],
}

// A cow next to a portal block it does not touch yet.
fn world(name: &str) -> World {
    let (mut s, id) = server(name);
    s.game.run_console_capture("gamerule spawn_mobs false");
    s.game.run_console_capture("kill @e[type=!player]");
    s.tick();
    let at = beside(&mut s, id);
    let [x, y, z] = at;
    s.game.run_console_capture(&format!(
        "summon cow {x}.5 {y} {z}.5 {{NoAI:1b,Tags:[\"t\"]}}"
    ));
    s.tick();
    let near = |e: &GameEntity| e.kind.name == "minecraft:cow" && e.pos.x.floor() as i32 == x;
    let cow = s
        .game
        .entities
        .ids()
        .into_iter()
        .find(|i| s.game.entities.get(*i).is_some_and(near))
        .expect("a cow");
    fake::listen();
    fake::clear_answers();
    fake::fired();
    World {
        s,
        built: Vec::new(),
        cow,
        at,
    }
}

impl World {
    // Puts the portal around the cow and lets one tick pass. Returns the portal events.
    fn step_in(&mut self, portal: &str) -> Vec<u16> {
        put(&mut self.s, self.at, portal, &[]);
        fake::fired();
        self.s.tick();
        fake::clear_answers();
        let fired = fake::fired();
        self.built = built(&fired);
        fired
            .iter()
            .map(|f| f.0)
            .filter(|k| ORDER.contains(k))
            .collect()
    }

    fn place(&mut self) -> (u8, [f64; 3]) {
        let e = self.s.game.entities.get(self.cow).expect("the cow");
        (e.dim, e.pos.to_array())
    }

    fn block(&mut self, dim: u8, at: [i32; 3]) -> &'static str {
        let state = self.s.game.with_dim(dim, |g| g.with_level(|l| l.block(at)));
        magnetite_block::state::name(state.expect("a world"))
    }
}

#[test]
fn a_cow_goes_to_the_end_and_plugins_hear_every_step() {
    let mut w = world("portal-end");
    let fired = w.step_in("minecraft:end_portal");
    // Only nether portals tell that an entity is ready.
    let steps = [ORDER[0], ORDER[2], ORDER[4]];
    assert_eq!(fired, steps);
    assert_eq!(w.built, ["END_PLATFORM"]);
    let (dim, pos) = w.place();
    assert_eq!((dim, pos[0], pos[2]), (END, 100.5, 0.5));
    assert_eq!(w.block(END, [100, 48, 0]), "minecraft:obsidian");
}

#[test]
fn a_refused_cow_stays_and_nothing_is_built() {
    for (step, seen) in [(0, &ORDER[..1]), (2, &[ORDER[0], ORDER[2]])] {
        let mut w = world(&format!("portal-no-{step}"));
        fake::answer(ORDER[step], vec![CANCELLED]);
        let fired = w.step_in("minecraft:end_portal");
        assert_eq!(fired, *seen);
        assert_eq!(w.place().0, OVERWORLD);
        assert_ne!(w.block(END, [100, 48, 0]), "minecraft:obsidian");
    }
}

#[test]
fn a_cow_kept_out_of_the_portal_block_never_enters() {
    let mut w = world("portal-inside");
    fake::answer(ids::INSIDE_BLOCK, vec![CANCELLED]);
    assert!(w.step_in("minecraft:end_portal").is_empty());
    assert_eq!(w.place().0, OVERWORLD);
}

#[test]
fn plugins_choose_where_a_portal_leads_and_how_fast_one_leaves_it() {
    let mut w = world("portal-moved");
    let to = [
        w.at[0] as f64 + 4.5,
        w.at[1] as f64 + 3.0,
        w.at[2] as f64 + 0.5,
    ];
    fake::answer_with(ids::PORTAL_TRAVEL, 0, |p| {
        p.int(i32::from(OVERWORLD));
        doubles(p, &[to[0], to[1], to[2], 45.0, 10.0]);
        p.int(0).int(0).int(0);
    });
    fake::answer_with(ids::PORTAL_EXIT, 0, |p| {
        p.int(i32::from(OVERWORLD));
        doubles(p, &[to[0], to[1] + 1.0, to[2], 45.0, 10.0, 0.0, 0.5, 0.0]);
    });
    w.step_in("minecraft:end_portal");
    let e = w.s.game.entities.get(w.cow).expect("the cow");
    assert_eq!(e.dim, OVERWORLD);
    assert_eq!((e.pos.x, e.pos.z), (to[0], to[2]));
    assert_eq!((e.pos.y, e.vel.y), (to[1] + 1.0, 0.5));
    assert_eq!((e.yaw, e.pitch), (45.0, 10.0));
}

#[test]
fn a_nether_portal_is_only_built_when_plugins_allow_it() {
    let mut w = world("portal-nether");
    let mut first = None;
    for create in [0, 1] {
        fake::answer_with(ids::PORTAL_TRAVEL, 0, |p| {
            p.int(i32::from(NETHER));
            doubles(p, &[40.0, 70.0, 40.0, 0.0, 0.0]);
            p.int(16).int(create).int(8);
        });
        let fired = w.step_in("minecraft:nether_portal");
        if create == 0 {
            assert_eq!(fired, ORDER[..3]);
            assert!(w.built.is_empty());
            first = Some(w.place().0);
            w.s.game.set_portal_cooldown(w.cow, 0);
        }
    }
    assert_eq!(first, Some(OVERWORLD));
    assert_eq!(w.built, ["NETHER_PAIR"]);
    let (dim, pos) = w.place();
    assert_eq!(dim, NETHER);
    assert!(
        (pos[0] - 40.0).abs() < 12.0 && (pos[2] - 40.0).abs() < 12.0,
        "{pos:?}"
    );
}

#[test]
fn portals_to_worlds_that_are_off_do_nothing() {
    let mut s = TestServer::with_config("portal-off", |c| {
        c.worlds.nether = false;
        c.worlds.end = false;
    });
    assert_eq!(s.game.world_keys(), ["minecraft:overworld"]);
    s.join(0, 1, false);
    s.tick();
    let id = *s.game.views.keys().next().expect("a player");
    let at = beside(&mut s, id);
    let pos = [at[0] as f64 + 0.5, at[1] as f64, at[2] as f64 + 0.5];
    let cow = s.game.summon("minecraft:cow", pos).expect("a cow");
    for portal in ["minecraft:end_portal", "minecraft:nether_portal"] {
        put(&mut s, at, portal, &[]);
        s.tick();
        s.tick();
        assert_eq!(s.game.entities.get(cow).map(|e| e.dim), Some(OVERWORLD));
    }
    let (_, said) = s
        .game
        .run_console_capture("execute in the_nether run say hi");
    assert!(said.contains("Unknown dimension"), "{said}");
}
