// In process checks of spears.

use super::Arena;
use super::spear::charge_tick;
use super::tests::{after_zombie_armor, health, mob, player, ready, world};
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::{Aabb, Effect, Vec3};
use magnetite_protocol::packets::play::EntityEvent;
use magnetite_protocol::{Decode, Packet};

// Runs work for a player with the whole world as the arena.
pub(super) fn with_arena(
    s: &mut TestServer,
    id: i32,
    f: impl FnOnce(&Arena<'_>, &mut GameEntity, &mut Vec<Effect>),
) -> Vec<Effect> {
    let mut fx = Vec::new();
    {
        let game = &s.game;
        let near = |area: &Aabb| game.ids_in(area);
        let ours = |_: i32| true;
        let reader = crate::explosion::Reader(&game.chunks);
        let arena = Arena {
            entities: &game.entities,
            tick: game.tick,
            blocks: &reader,
            near: &near,
            ours: &ours,
            teams: Some(&game.world.cmd.scoreboard),
            dragons: &game.dragons,
            shielded: &|who, at| game.spawn_protected(who, at),
        };
        // Safe because the test runs alone and the work never borrows the player twice.
        let p = unsafe { game.entities.get_unchecked(id) }.expect("player");
        f(&arena, p, &mut fx);
    }
    let kept: Vec<Effect> = fx
        .iter()
        .filter_map(|f| match f {
            Effect::Tracking { id, packet } => Some(Effect::Tracking {
                id: *id,
                packet: packet.clone(),
            }),
            Effect::Sound { pos, packet } => Some(Effect::Sound {
                pos: *pos,
                packet: packet.clone(),
            }),
            _ => None,
        })
        .collect();
    s.game.apply_effects(fx);
    kept
}

// Packets of one kind the effects sent to trackers.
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

// A player charging an iron spear along x at a speed in blocks per second.
fn charging(s: &mut TestServer, id: i32, y: f64, speed: f64) {
    ready(
        s,
        id,
        Vec3::new(0.5, y, 0.5),
        enchanted_stack("iron_spear", &[]),
    );
    let tick = s.game.tick;
    let p = player(s, id);
    crate::interact::hold_use(p, 0, tick);
    let st = crate::survival::state(p).expect("state");
    st.melee.known_movement = Vec3::new(speed / 20.0, 0.0, 0.0);
    st.melee.stabbed.clear();
}

fn charge(s: &mut TestServer, id: i32, used: i32) -> Vec<Effect> {
    let spear = super::main_hand(player(s, id));
    with_arena(s, id, |a, p, fx| charge_tick(a, p, &spear, 0, used, fx))
}

#[test]
fn a_fast_charge_damages_knocks_back_once_per_contact() {
    let (mut s, ids, y) = world("spear-charge", 1);
    let pid = ids[0];
    charging(&mut s, pid, y, 12.0);
    let z = mob(&mut s, "minecraft:zombie", Vec3::new(3.5, y, 0.5));
    let before = health(&mut s, z);
    // Inside the twelve tick delay nothing happens.
    charge(&mut s, pid, 11);
    assert_eq!(health(&mut s, z), before);
    let fx = charge(&mut s, pid, 22);
    // The base attack damage of one and the floor of twelve times ninety five hundredths.
    assert_eq!(health(&mut s, z), before - after_zombie_armor(1.0 + 11.0));
    let v = s.game.entities.get_mut(z).expect("zombie").vel;
    assert!(v.x > 0.3, "{v:?}");
    let events: Vec<EntityEvent> = tracked(&fx);
    assert!(events.iter().any(|e| e.entity_id == pid && e.event == 2));
    // The same zombie is spared for the ten tick contact cooldown.
    let after = health(&mut s, z);
    let fx = charge(&mut s, pid, 23);
    assert_eq!(health(&mut s, z), after);
    assert!(tracked::<EntityEvent>(&fx).is_empty());
}
