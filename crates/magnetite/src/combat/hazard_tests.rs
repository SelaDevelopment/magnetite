// In process checks of mob swings.

use super::tests::{player, world};
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::{BlockView, Effect, SplashHit, Vec3};
use magnetite_protocol::packets::play::EntityEvent;
use magnetite_protocol::types::{ComponentValue, ItemStack};
use magnetite_protocol::{Decode, Packet};

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).expect("block")
}

fn stack(name: &str) -> ItemStack {
    enchanted_stack(name, &[])
}

// Packets of one kind in a list of effects.
fn tracked<P: Packet + Decode>(fx: &[Effect]) -> Vec<P> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Tracking { packet, .. } => {
                let mut r = packet.as_slice();
                let id = magnetite_protocol::read_varint(&mut r).ok()?;
                (id == P::ID).then_some(())?;
                P::decode(&mut r).ok()
            }
            _ => None,
        })
        .collect()
}

// Water up to a level with stone below.
struct Pool {
    top: i32,
    floor: i32,
}

impl BlockView for Pool {
    fn block(&self, _: i32, y: i32, _: i32) -> u32 {
        if y < self.floor {
            state("stone")
        } else if y < self.top {
            state("water")
        } else {
            0
        }
    }
}

fn air(e: &mut GameEntity) -> i32 {
    crate::survival::state(e).expect("state").air
}

// One environment tick of a player in the pool.
fn breathe(e: &mut GameEntity, pool: &Pool, tick: u64) -> Vec<Effect> {
    let mut fx = Vec::new();
    crate::survival::hazards::environment(e, pool, tick, false, &mut fx);
    fx
}

#[test]
fn a_player_under_water_loses_air_and_drowns_with_bubbles() {
    let (mut s, ids, _) = world("player-drown", 1);
    let pid = ids[0];
    let pool = Pool { top: 70, floor: 60 };
    let p = player(&mut s, pid);
    p.pos = Vec3::new(0.5, 62.0, 0.5);
    let before = crate::survival::state(p).expect("state").health;
    breathe(p, &pool, 1);
    assert_eq!(air(p), 299, "one less each tick");
    crate::survival::state(p).expect("state").air = -19;
    let fx = breathe(p, &pool, 2);
    assert_eq!(air(p), 0, "the air starts over after the hit");
    let events: Vec<EntityEvent> = tracked(&fx);
    assert!(events.iter().any(|e| e.entity_id == pid && e.event == 67));
    let after = crate::survival::state(p).expect("state").health;
    assert_eq!(before - after, 2.0, "two points of drowning");
    // Out of the water the air comes back four at a time.
    p.pos = Vec3::new(0.5, 71.0, 0.5);
    breathe(p, &pool, 30);
    assert_eq!(air(p), 4);
}

// Breaks a splash or lingering potion somewhere.
fn throw(s: &mut TestServer, potion: &str, at: Vec3, owner: Option<i32>, lingering: bool) {
    let mut item = stack("splash_potion");
    let pid = magnetite_data::registries::POTION
        .id(potion)
        .expect("potion") as i32;
    let kind = magnetite_data::registries::DATA_COMPONENT_TYPE
        .id("potion_contents")
        .expect("component") as i32;
    item.components
        .added
        .push(magnetite_protocol::types::TypedComponent {
            kind,
            value: ComponentValue::PotionContents(magnetite_protocol::types::PotionContents {
                potion: Some(magnetite_protocol::types::VarInt(pid)),
                custom_color: None,
                custom_effects: Vec::new(),
                custom_name: None,
            }),
        });
    let by_player = owner.is_some_and(|o| s.game.entities.get(o).is_some_and(|e| e.is_player()));
    crate::vehicles::potions::splash(
        &mut s.game,
        SplashHit {
            pos: at,
            item,
            owner,
            by_player,
            lingering,
            hit: None,
            potion: -1,
            block: None,
        },
    );
}

#[test]
fn an_empty_lingering_potion_leaves_the_cloud_plugins_want() {
    use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
    let (mut s, _, y) = world("potion-empty", 1);
    let mut breaks = |potion: &str, answer: Vec<u8>| {
        fake::listen();
        fake::answer(ids::POTION_SPLASH, answer);
        throw(&mut s, potion, Vec3::new(0.5, y, 0.5), None, true);
        fake::clear_answers();
        fake::fired();
        let ids = s.game.entities.ids();
        let clouds = ids.iter().filter(|&&id| {
            let e = s.game.entities.get(id);
            e.is_some_and(|e| e.kind.name == "minecraft:area_effect_cloud")
        });
        let n = clouds.count();
        s.game
            .run_console_capture("kill @e[type=area_effect_cloud]");
        n
    };
    assert_eq!(breaks("awkward", vec![0, 0, 0, 0, 0]), 0);
    assert_eq!(breaks("awkward", vec![0, 1, 0, 0, 0]), 1);
    assert_eq!(breaks("harming", vec![0, 0, 0, 0, 0]), 1);
    assert_eq!(breaks("harming", vec![CANCELLED]), 0);
}
