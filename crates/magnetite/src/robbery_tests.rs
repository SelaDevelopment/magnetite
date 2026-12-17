// Piglins mind what players do to the gold around them.

use super::jukebox_menu_tests::{click, put};
use super::*;
use crate::game::test_server::TestServer;
use magnetite_protocol::packets::play::{Inbound, PlayerAction, player_action_kind};
use magnetite_protocol::types::BlockPos;

// A player in a gold helmet with a calm piglin on one side and a block on the other.
struct Scene {
    s: TestServer,
    player: i32,
    piglin: i32,
    block: [i32; 3],
}

impl Scene {
    fn new(name: &'static str, block: &str) -> Self {
        let mut s = TestServer::new(name);
        s.join(0, 1, false);
        s.ingest();
        let player = *s.game.views.keys().next().expect("player");
        if let Some(p) = s.game.entities.get_mut(player).and_then(|e| e.player_mut()) {
            p.awaiting_teleport = None;
        }
        s.game
            .run_console_capture("item replace entity @a armor.head with golden_helmet");
        let at = s.game.ent(player).expect("player").pos;
        let cell = [
            at.x.floor() as i32 + 2,
            at.y.floor() as i32,
            at.z.floor() as i32,
        ];
        put(&mut s, cell, block);
        let spot = [at.x - 3.0, at.y, at.z];
        let piglin = s.game.summon("minecraft:piglin", spot).expect("a piglin");
        let mut scene = Self {
            s,
            player,
            piglin,
            block: cell,
        };
        for _ in 0..40 {
            scene.s.tick();
        }
        assert_eq!(scene.target(), None, "gold keeps the peace");
        scene
    }

    fn mode(&mut self, mode: &str) {
        self.s
            .game
            .run_console_capture(&format!("gamemode {mode} @a"));
    }

    fn target(&self) -> Option<i32> {
        let e = self.s.game.ent(self.piglin).expect("a piglin");
        e.mob().expect("a mob").x.target
    }

    // Breaks the block at once.
    fn smash(&mut self) {
        self.mode("creative");
        let p = PlayerAction {
            action: player_action_kind::START_DESTROY_BLOCK,
            pos: BlockPos {
                x: self.block[0],
                y: self.block[1],
                z: self.block[2],
            },
            face: 1,
            sequence: 1,
        };
        let bytes = p.to_bytes();
        let mut r = bytes.as_slice();
        let id = magnetite_protocol::read_varint(&mut r).expect("packet id");
        self.s.game.views[&self.player]
            .link
            .inbound
            .push(Inbound::Other(id, r.to_vec()));
        self.s.tick();
        let block = self.block;
        let left = self.s.game.with_level(|l| l.block(block));
        assert!(magnetite_data::blocks::is_air_state(left), "it broke");
        self.mode("survival");
    }

    // Who the piglin goes for a little later.
    fn outcome(&mut self) -> Option<i32> {
        for _ in 0..6 {
            self.s.tick();
        }
        self.target()
    }
}

#[test]
fn opening_a_chest_angers_piglins() {
    let mut scene = Scene::new("robbed-chest", "minecraft:chest");
    click(&mut scene.s, scene.player, scene.block);
    assert_eq!(scene.outcome(), Some(scene.player));
}

#[test]
fn opening_a_workbench_does_not() {
    let mut scene = Scene::new("used-workbench", "minecraft:crafting_table");
    click(&mut scene.s, scene.player, scene.block);
    assert_eq!(scene.outcome(), None);
}

#[test]
fn breaking_gold_angers_piglins() {
    let mut scene = Scene::new("mined-gold", "minecraft:gold_block");
    scene.smash();
    assert_eq!(scene.outcome(), Some(scene.player));
}

#[test]
fn breaking_stone_does_not() {
    let mut scene = Scene::new("mined-stone", "minecraft:stone");
    scene.smash();
    assert_eq!(scene.outcome(), None);
}
