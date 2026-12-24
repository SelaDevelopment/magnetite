// Signs that open their editor or run their click actions.

use super::*;
use crate::entities::TileOut;
use crate::game::test_server::TestServer;
use crate::host_ops::Pending;
use crate::menu_asks::tests::{Fired, beside, got, hold, of, put, run, send, server};
use magnetite_entity::plugin_hooks::{CANCELLED, fake};
use magnetite_inventory::stack::make;
use magnetite_protocol::packets::play::UseItemOn;
use magnetite_protocol::types::BlockPos;

// The front of a sign with one line that runs a command.
fn command(line: &str) -> Tag {
    let mut action = Compound::new();
    action.insert("action".into(), Tag::String("run_command".into()));
    action.insert("command".into(), Tag::String(line.into()));
    let mut text = Compound::new();
    text.insert("text".into(), Tag::String("Click".into()));
    text.insert("click_event".into(), Tag::Compound(action));
    let blank = || Tag::String(String::new());
    let lines = vec![Tag::Compound(text), blank(), blank(), blank()];
    let mut side = Compound::new();
    side.insert("messages".into(), Tag::List(lines));
    Tag::Compound(side)
}

fn click(
    s: &mut TestServer,
    id: i32,
    at: [i32; 3],
    answers: &(dyn Fn() + Sync),
) -> (Fired, TileOut) {
    let [x, y, z] = at;
    run(s, id, answers, &|ctx| {
        let p = UseItemOn {
            hand: 0,
            pos: BlockPos { x, y, z },
            face: 3,
            click_x: 0.5,
            click_y: 0.5,
            click_z: 0.5,
            inside: false,
            world_border: false,
            sequence: 1,
        };
        send(ctx, &p);
    })
}

fn commands(out: &TileOut) -> Vec<&str> {
    out.blocks
        .sign_commands
        .iter()
        .map(|c| c.2.as_str())
        .collect()
}

#[test]
fn signs_run_commands_plugins_allow() {
    let (mut s, id) = server("sign-command");
    let at = beside(&mut s, id);
    let yes = Tag::Byte(1);
    let sides = [
        ("front_text", command("say hi")),
        ("back_text", command("say hi")),
        ("is_waxed", yes.clone()),
        ("allow_op_features", yes),
    ];
    put(&mut s, at, "minecraft:oak_sign", &sides);
    let (fired, out) = click(&mut s, id, at, &|| {});
    let mut a = of(&fired, ids::SIGN_COMMAND).expect("the event");
    assert_eq!(a.int(), Some(id));
    assert_eq!([a.int(), a.int(), a.int()], at.map(Some));
    a.int();
    assert_eq!(a.str().as_deref(), Some("/say hi"));
    assert_eq!(commands(&out), ["say hi"]);
    assert!(of(&fired, ids::SIGN_OPEN).is_none());
    let other = || {
        fake::answer_with(ids::SIGN_COMMAND, 0, |p| {
            p.str("/say bye");
        });
    };
    assert_eq!(commands(&click(&mut s, id, at, &other).1), ["say bye"]);
    let stop = || fake::answer(ids::SIGN_COMMAND, vec![CANCELLED]);
    assert!(commands(&click(&mut s, id, at, &stop).1).is_empty());
    // Commands stay off without the flag of the sign.
    put(&mut s, at, "minecraft:oak_sign", &sides[..3]);
    s.drain();
    let (fired, out) = click(&mut s, id, at, &|| {});
    assert!(commands(&out).is_empty() && of(&fired, ids::SIGN_COMMAND).is_none());
    assert_eq!(got::<SystemChat>(&mut s).len(), 1);
}

#[test]
fn plugins_keep_sign_editors_shut() {
    let (mut s, id) = server("sign-editor");
    let at = beside(&mut s, id);
    put(&mut s, at, "minecraft:oak_sign", &[]);
    let stop = || fake::answer(ids::SIGN_OPEN, vec![CANCELLED]);
    let (fired, _) = click(&mut s, id, at, &stop);
    let mut a = of(&fired, ids::SIGN_OPEN).expect("the event");
    assert_eq!(a.int(), Some(id));
    assert_eq!([a.int(), a.int(), a.int()], at.map(Some));
    a.int();
    assert_eq!(a.str().as_deref(), Some("INTERACT"));
    assert!(got::<OpenSignEditor>(&mut s).is_empty());
    click(&mut s, id, at, &|| {});
    assert_eq!(got::<OpenSignEditor>(&mut s).len(), 1);
    // A waxed sign has no editor.
    put(
        &mut s,
        at,
        "minecraft:oak_sign",
        &[("is_waxed", Tag::Byte(1))],
    );
    let (fired, _) = click(&mut s, id, at, &|| {});
    assert!(of(&fired, ids::SIGN_OPEN).is_none());
}

#[test]
fn dye_colors_a_sign_without_opening_its_editor() {
    let (mut s, id) = server("sign-dye");
    let at = beside(&mut s, id);
    let mut side = Compound::new();
    let lines = ["Hi", "", "", ""].map(|l| Tag::String(l.into()));
    side.insert("messages".into(), Tag::List(lines.to_vec()));
    let sides = ["front_text", "back_text"].map(|k| (k, Tag::Compound(side.clone())));
    put(&mut s, at, "minecraft:oak_sign", &sides);
    hold(&mut s, id, make("minecraft:red_dye", 2));
    let (fired, _) = click(&mut s, id, at, &|| {});
    assert!(of(&fired, ids::SIGN_OPEN).is_none());
    // A blank sign takes no dye and opens its editor.
    put(&mut s, at, "minecraft:oak_sign", &[]);
    let (fired, _) = click(&mut s, id, at, &|| {});
    assert!(of(&fired, ids::SIGN_OPEN).is_some());
}

#[test]
fn typed_lines_take_the_old_style_and_the_text_of_plugins() {
    use crate::plugin_events::fake as events;
    use magnetite_jvm::events as ev;
    use magnetite_jvm::wire::{WireReader, WireWriter};
    let (mut s, id) = server("sign-lines");
    let at = beside(&mut s, id);
    let [x, y, z] = at;
    let host = s.game.host.clone();
    let mut waxes = Vec::new();
    let mut write = |data: &[(&str, Tag)], answer: &(dyn Fn() + Sync)| -> Vec<Component> {
        let mut data = data.to_vec();
        data.push((EDITOR, Tag::Int(id)));
        put(&mut s, at, "minecraft:oak_sign", &data);
        run(&mut s, id, answer, &|ctx| {
            ctx.player.player_mut().expect("player").actions.sign = Some(at);
            let p = SignUpdate {
                pos: BlockPos { x, y, z },
                lines: ["Hi", "", "", ""].map(String::from),
                side: 1,
            };
            send(ctx, &p);
            events::forget();
        });
        let sign = s
            .game
            .with_level(|l| l.block_entity(at).map(|be| be.data.clone()));
        let sign = sign.expect("the sign");
        waxes.push(super::waxed(&sign));
        let lines = lines_of(&sign, "front_text");
        lines.iter().map(Component::from_nbt).collect()
    };
    let styled = [("front_text", command("say hi"))];
    let lines = write(&styled, &|| {});
    let old: Compound = [("front_text".to_owned(), command("say hi"))]
        .into_iter()
        .collect();
    let hi = line(lines_of(&old, "front_text").first(), "Hi");
    assert!(hi.style.click.is_some());
    assert_eq!(lines[0], hi);
    let host = host.clone();
    let told = write(&styled, &|| {
        let host = host.clone();
        events::answer(ev::SIGN_CHANGE, move |payload| {
            let mut be = magnetite_world::BlockEntity::new("minecraft:sign");
            be.data.insert("is_waxed".into(), Tag::Byte(1));
            be.data.insert("front_text".into(), command("say lost"));
            let queued = Pending::BlockEntity {
                dim: 0,
                pos: at,
                be,
            };
            host.ops.lock().pending.push(queued);
            let mut r = WireReader::new(payload);
            for _ in 0..5 {
                r.int();
            }
            let typed = r.str().expect("line").to_owned();
            assert!(typed.contains("say hi") && typed.contains("Hi"));
            let mut w = WireWriter::new();
            w.str("{\"text\":\"Red\",\"color\":\"red\"}");
            w.str(&typed).str("\"\"").str("\"\"");
            let mut out = vec![0];
            out.extend(w.finish());
            out
        });
    });
    assert_eq!(told[0], Component::text("Red").color(NamedColor::Red));
    assert_eq!(told[1], hi);
    // A cancelled edit and a waxed sign keep the old text.
    let kept = write(&styled, &|| {
        events::answer(ev::SIGN_CHANGE, |_| vec![CANCELLED])
    });
    assert_eq!(kept[0].style, hi.style);
    assert_ne!(kept[0], hi);
    let waxed = [styled[0].clone(), ("is_waxed", Tag::Byte(1))];
    assert_eq!(write(&waxed, &|| {}), kept);
    assert_eq!(
        waxes,
        [false, true, false, true],
        "the wax of a plugin stays"
    );
}

#[test]
fn typed_lines_lose_only_real_color_codes() {
    assert_eq!(strip_formatting("\u{a7}aHi\u{a7}L!"), "Hi!");
    assert_eq!(strip_formatting("5\u{a7} off\u{a7}"), "5\u{a7} off\u{a7}");
    assert_eq!(strip_formatting("\u{a7}\u{a7}ab"), "\u{a7}b");
}

#[test]
fn only_the_last_player_at_the_editor_writes_a_sign() {
    let (mut s, id) = server("sign-other");
    let at = beside(&mut s, id);
    let [x, y, z] = at;
    let mut write = |change: &dyn Fn(&mut TestServer)| {
        put(&mut s, at, "minecraft:oak_sign", &[]);
        click(&mut s, id, at, &|| {});
        change(&mut s);
        run(&mut s, id, &|| {}, &|ctx| {
            let p = SignUpdate {
                pos: BlockPos { x, y, z },
                lines: ["Hi", "", "", ""].map(String::from),
                side: 1,
            };
            send(ctx, &p);
        });
        let sign = s.game.with_level(|l| {
            let be = l.block_entity(at).expect("the sign");
            be.data.clone()
        });
        let lines = lines_of(&sign, "front_text");
        (!lines.is_empty(), sign.get(EDITOR).cloned())
    };
    let editor = |who: i32| {
        move |s: &mut TestServer| {
            s.game.with_level(|l| {
                let be = l.block_entity_mut(at).expect("the sign");
                be.data.insert(EDITOR.into(), Tag::Int(who));
            });
        }
    };
    assert_eq!(write(&|_| {}), (true, None));
    assert_eq!(write(&editor(id + 1)), (false, Some(Tag::Int(id + 1))));
    // New data of a plugin leaves the player at the editor.
    let plugin = |s: &mut TestServer| {
        s.game.with_level(|l| {
            let mut be = magnetite_world::BlockEntity::new("minecraft:sign");
            be.data.insert(EDITOR.into(), Tag::Int(id + 1));
            let new = Pending::BlockEntity {
                dim: 0,
                pos: at,
                be,
            };
            assert!(crate::host_tiles::land_in(l, new));
        });
    };
    assert_eq!(write(&plugin), (true, None));
}
