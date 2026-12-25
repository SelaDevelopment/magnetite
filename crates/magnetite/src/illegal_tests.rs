// Kicks for packets no client would send.

use super::{MOST_TAKEN, handle_packets};
use crate::menu_asks::tests::{Fired, beside, got, held, hold, put, run, send, server};
use crate::packets::PlayerCtx;
use magnetite_data::packets::play::serverbound as sb;
use magnetite_entity::Vec3;
use magnetite_entity::plugin_hooks::{fake, ids};
use magnetite_inventory::stack::item_id;
use magnetite_protocol::packets::config::ClientInformation;
use magnetite_protocol::packets::play::player_action_kind as kind;
use magnetite_protocol::packets::play::{self as p, Inbound};
use magnetite_protocol::types::{BlockPos, HashedStack, ItemStack, VarInt};

// The causes of the kicks plugins heard of.
fn causes(fired: Fired) -> Vec<String> {
    fired
        .into_iter()
        .filter(|f| f.0 == ids::KICK)
        .map(|(_, p)| {
            let mut r = fake::read(&p);
            r.int();
            r.str();
            r.str().expect("a cause")
        })
        .collect()
}

fn kicks(name: &str, work: &(dyn Fn(&mut PlayerCtx<'_, '_, '_>) + Sync)) -> Vec<String> {
    let (mut s, id) = server(name);
    hold(&mut s, id, ItemStack::new(item_id("minecraft:stone"), 64));
    causes(run(&mut s, id, &|| (), work).0)
}

fn take(ctx: &mut PlayerCtx<'_, '_, '_>, packet: Inbound) {
    let link = ctx.player.player().expect("a player").link.clone();
    while link.inbound.pop().is_some() {}
    link.inbound.push(packet);
    handle_packets(ctx.shared, ctx.id, ctx.player);
}

fn step(x: f64, yaw: f32) -> Inbound {
    Inbound::Move(p::MovePlayer {
        pos: Some([x, 0.0, 0.0]),
        rot: Some([yaw, 0.0]),
        on_ground: true,
        horizontal_collision: false,
    })
}

#[test]
fn only_items_of_creative_players_are_read() {
    let sent = |ctx: &mut PlayerCtx<'_, '_, '_>| {
        for body in [vec![0, 36, 0], vec![0, 36, 1, 1, 200], vec![0, 36, 0, 0]] {
            crate::packets::route(ctx, sb::SET_CREATIVE_MODE_SLOT, &body);
        }
    };
    assert!(kicks("unread-item", &sent).is_empty());
    let got = kicks("unreadable-item", &|ctx| {
        ctx.player.player_mut().expect("a player").creative = true;
        sent(ctx);
    });
    assert_eq!(got, ["ILLEGAL_ACTION"; 2]);
}

#[test]
fn moves_without_real_numbers_get_kicked() {
    let got = kicks("illegal-move", &|ctx| {
        take(ctx, step(1.0, 0.0));
        take(ctx, step(f64::NAN, 0.0));
        take(ctx, step(1.0, f32::INFINITY));
    });
    assert_eq!(got, ["INVALID_PLAYER_MOVEMENT"; 2]);
}

#[test]
fn bad_settings_and_slots_get_kicked() {
    let got = kicks("illegal-slot", &|ctx| {
        take(ctx, Inbound::SetCarriedItem(p::SetCarriedItem { slot: 3 }));
        take(ctx, Inbound::SetCarriedItem(p::SetCarriedItem { slot: 9 }));
        let info = ClientInformation {
            language: "en_us".into(),
            view_distance: -1,
            chat_visibility: 0,
            chat_colors: true,
            skin_parts: 0,
            main_hand: 1,
            text_filtering: false,
            allows_listing: true,
            particle_status: 0,
        };
        take(ctx, Inbound::ClientInformation(info));
    });
    assert_eq!(got, ["ILLEGAL_ACTION"; 2]);
}

#[test]
fn a_flood_of_drops_gets_kicked() {
    let drop = p::PlayerAction {
        action: kind::DROP_ITEM,
        pos: BlockPos { x: 0, y: 0, z: 0 },
        face: 0,
        sequence: 0,
    };
    let (mut s, id) = server("illegal-drop");
    hold(&mut s, id, ItemStack::new(item_id("minecraft:stone"), 64));
    let work = |times| {
        let drop = &drop;
        move |ctx: &mut PlayerCtx<'_, '_, '_>| (0..times).for_each(|_| send(ctx, drop))
    };
    let first = run(&mut s, id, &|| (), &work(20)).0;
    assert!(causes(first).is_empty());
    assert_eq!(held(&mut s, id).count, 44);
    s.game.tick += 1;
    let second = run(&mut s, id, &|| (), &work(21)).0;
    assert_eq!(causes(second), ["ILLEGAL_ACTION"]);
    assert_eq!(held(&mut s, id).count, 24);
}

#[test]
fn negative_sequences_get_kicked() {
    let got = kicks("illegal-sequence", &|ctx| {
        send(
            ctx,
            &p::PlayerAction {
                action: kind::ABORT_DESTROY_BLOCK,
                pos: BlockPos { x: 0, y: 0, z: 0 },
                face: 0,
                sequence: -1,
            },
        );
    });
    assert_eq!(got, ["ILLEGAL_ACTION"]);
}

#[test]
fn large_and_hasty_books_get_kicked() {
    let book = |page: String, pages: usize| p::EditBook {
        slot: 0,
        pages: vec![page; pages],
        title: None,
    };
    let got = kicks("illegal-book", &|ctx| {
        send(ctx, &book("a".repeat(1024), 2));
        assert!(
            ctx.player
                .player()
                .expect("a player")
                .actions
                .book_tick
                .is_some()
        );
        send(ctx, &book("a".into(), 1));
        send(ctx, &book("\u{20ac}".repeat(1024), 100));
    });
    assert_eq!(got, ["ILLEGAL_ACTION"; 2]);
}

#[test]
fn vehicles_moved_nowhere_get_their_driver_kicked() {
    let (mut s, id) = server("illegal-vehicle");
    let at = s.game.ent(id).expect("a player").pos;
    let boat = s
        .game
        .summon("minecraft:oak_boat", at.to_array())
        .expect("a boat");
    s.game
        .run_console_capture("ride @a[limit=1] mount @e[type=minecraft:oak_boat,limit=1]");
    assert_eq!(s.game.ent(id).expect("a player").vehicle, Some(boat));
    let go = |x: f64, yaw: f32| p::MoveVehicleIn {
        to: p::EntityPosRot {
            pos: p::EntityVec3 {
                x,
                y: at.y,
                z: at.z,
            },
            yaw,
            pitch: 0.0,
        },
        on_ground: true,
    };
    let (fired, _) = run(&mut s, id, &|| (), &|ctx| {
        send(ctx, &go(at.x, 0.0));
        send(ctx, &go(f64::NAN, 0.0));
        send(ctx, &go(at.x, f32::NAN));
    });
    assert_eq!(causes(fired), ["INVALID_VEHICLE_MOVEMENT"; 2]);
}

#[test]
fn many_vehicle_moves_in_one_tick_get_no_further() {
    let (mut s, id) = server("illegal-vehicle-speed");
    let at = s.game.ent(id).expect("a player").pos + Vec3::new(0.0, 30.0, 0.0);
    let boat = s
        .game
        .summon("minecraft:oak_boat", at.to_array())
        .expect("a boat");
    s.game
        .run_console_capture("ride @a[limit=1] mount @e[type=minecraft:oak_boat,limit=1]");
    let e = s.game.entities.get_mut(id).expect("a player");
    e.player_mut().expect("a player").awaiting_teleport = None;
    let went = |s: &mut crate::game::test_server::TestServer, times: i32, step: f64| {
        let boat_at =
            |s: &crate::game::test_server::TestServer| s.game.ent(boat).expect("a boat").pos;
        let from = boat_at(s);
        run(s, id, &|| (), &|ctx| {
            for i in 1..=times {
                let pos = p::EntityVec3 {
                    x: from.x + step * f64::from(i),
                    y: from.y,
                    z: from.z,
                };
                let to = p::EntityPosRot {
                    pos,
                    yaw: 0.0,
                    pitch: 0.0,
                };
                send(
                    ctx,
                    &p::MoveVehicleIn {
                        to,
                        on_ground: false,
                    },
                );
            }
        });
        s.game.tick += 1;
        boat_at(s).x - from.x
    };
    assert_eq!(went(&mut s, 1, 2.0), 2.0);
    assert_eq!(went(&mut s, 3, -2.0), -6.0);
    let far = went(&mut s, 40, 1.0);
    assert!(far < 23.0, "{far}");
}

#[test]
fn a_tick_takes_only_so_many_packets_and_one_question() {
    let (mut s, id) = server("illegal-many");
    let ask = |n: i32| {
        Inbound::CommandSuggestion(p::CommandSuggestion {
            id: n,
            command: "/he".into(),
        })
    };
    let link = |ctx: &PlayerCtx<'_, '_, '_>| ctx.player.player().expect("a player").link.clone();
    run(&mut s, id, &|| (), &|ctx| {
        let link = link(ctx);
        while link.inbound.pop().is_some() {}
        (0..MOST_TAKEN as i32 + 5).for_each(|n| link.inbound.push(ask(n)));
        while ctx.shared.suggestions.pop().is_some() {}
        handle_packets(ctx.shared, ctx.id, ctx.player);
        let asked = || ctx.shared.suggestions.pop().map(|(_, n, _)| n);
        assert_eq!((asked(), asked()), (Some(MOST_TAKEN as i32 - 1), None));
        handle_packets(ctx.shared, ctx.id, ctx.player);
        let asked = || ctx.shared.suggestions.pop().map(|(_, n, _)| n);
        assert_eq!((asked(), asked()), (Some(MOST_TAKEN as i32 + 4), None));
    });
}

#[test]
fn questions_with_control_characters_get_no_answer() {
    let (mut s, id) = server("illegal-question");
    let asked = |ctx: &mut PlayerCtx<'_, '_, '_>, command: &str| {
        let ask = p::CommandSuggestion {
            id: 1,
            command: command.into(),
        };
        let link = ctx.player.player().expect("a player").link.clone();
        link.inbound.push(Inbound::CommandSuggestion(ask));
        while ctx.shared.suggestions.pop().is_some() {}
        handle_packets(ctx.shared, ctx.id, ctx.player);
        ctx.shared.suggestions.pop().is_some()
    };
    run(&mut s, id, &|| (), &|ctx| {
        assert!(asked(ctx, "/say h\u{e9} "));
        for mark in ['\u{1}', '\n', '\u{7f}'] {
            assert!(!asked(ctx, &format!("{mark}say ")));
            assert!(!asked(ctx, &format!("/say {mark}")));
        }
    });
}

#[test]
fn effects_a_beacon_lacks_get_kicked() {
    let (mut s, id) = server("illegal-beacon");
    let at = beside(&mut s, id);
    put(&mut s, at, "minecraft:beacon", &[]);
    hold(&mut s, id, ItemStack::new(item_id("minecraft:emerald"), 1));
    run(&mut s, id, &|| (), &|ctx| {
        crate::containers::open_block(ctx, at)
    });
    let window = got::<p::OpenScreen>(&mut s)
        .pop()
        .expect("a menu")
        .container_id;
    let (fired, _) = run(&mut s, id, &|| (), &|ctx| {
        let quick = p::ContainerClick {
            container_id: window,
            state_id: 0,
            slot: 28,
            button: 0,
            input: 1,
            changed_slots: Vec::new(),
            carried: HashedStack::Empty,
        };
        send(ctx, &quick);
        send(
            ctx,
            &p::SetBeacon {
                primary: Some(VarInt(0)),
                secondary: None,
            },
        );
    });
    assert_eq!(held(&mut s, id).count, 0);
    assert_eq!(causes(fired), ["ILLEGAL_ACTION"]);
}

#[test]
fn attacks_on_items_and_oneself_get_kicked() {
    let (mut s, id) = server("illegal-attack");
    let at = s.game.ent(id).expect("a player").pos + Vec3::new(1.0, 0.0, 0.0);
    let near = |s: &mut crate::game::test_server::TestServer, kind: &str| {
        s.game.summon(kind, at.to_array()).expect("an entity")
    };
    let arrow = near(&mut s, "minecraft:arrow");
    let orb = near(&mut s, "minecraft:experience_orb");
    let cow = near(&mut s, "minecraft:cow");
    let (fired, _) = run(&mut s, id, &|| (), &|ctx| {
        for target in [arrow, orb, id, cow] {
            let fx = &mut ctx.out.effects;
            crate::entities::attack_target(ctx.lease, ctx.shared, id, ctx.player, target, fx);
        }
    });
    let want = [
        "INVALID_ENTITY_ATTACKED",
        "INVALID_ENTITY_ATTACKED",
        "SELF_INTERACTION",
    ];
    assert_eq!(causes(fired), want);
}
