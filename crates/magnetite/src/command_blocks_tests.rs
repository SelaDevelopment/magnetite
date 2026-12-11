// Command blocks and command block minecarts on a small flat world, no bots.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{Inbound, UseItemOn};

fn world(name: &str) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(&format!("cmdblock-{name}"));
    for x in -3..=3 {
        for z in -3..=3 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1].floor() as i32 + 3;
    (s, pid, y)
}

fn state(name: &str, facing: &str, conditional: bool) -> u32 {
    let s = magnetite_data::blocks::default_state(name).expect("block");
    let s = magnetite_block::state::with(s, "facing", facing);
    magnetite_block::state::with(s, "conditional", if conditional { "true" } else { "false" })
}

// A command block with a command, like setting it from its screen.
fn place(s: &mut TestServer, at: Pos, st: u32, command: &str) {
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, st, magnetite_block::flags::ALL);
    });
    let d = data_mut(&mut s.game, at).expect("command block entity");
    d.insert("Command".into(), Tag::String(command.into()));
}

fn set(s: &mut TestServer, at: Pos, name: &str) {
    let st = magnetite_data::blocks::default_state(name).expect("block");
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, st, magnetite_block::flags::ALL);
    });
}

fn name_at(s: &TestServer, at: Pos) -> &'static str {
    magnetite_block::state::name(state_at(&s.game, at))
}

fn saved(s: &TestServer, at: Pos) -> BaseCommand {
    BaseCommand::load(data(&s.game, at).expect("command block entity"))
}

// Runs whole ticks until a check holds, false when it never did.
fn ticks_until(s: &mut TestServer, n: usize, check: impl Fn(&TestServer) -> bool) -> bool {
    for _ in 0..n {
        s.tick();
        if check(s) {
            return true;
        }
    }
    false
}

fn op(s: &mut TestServer, pid: i32) {
    let link = s
        .game
        .views
        .get(&pid)
        .map(|v| v.link.clone())
        .expect("view");
    let profile = magnetite_command::lists::Profile {
        uuid: link.uuid(),
        name: link.profile.name.clone(),
    };
    s.game.lists.lock().set_level(profile, 4);
}

// System chat translation keys player number zero got.
fn chat_keys(s: &mut TestServer) -> Vec<String> {
    s.packets(0)
        .iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == SystemChat::ID).then_some(())?;
            let c = SystemChat::decode(&mut r).ok()?;
            match c.message.content {
                magnetite_text::Content::Translate { key, .. } => Some(key),
                _ => None,
            }
        })
        .collect()
}

#[test]
fn saved_commands_keep_the_vanilla_keys() {
    let mut c = Compound::new();
    c.insert("Command".into(), Tag::String("say hi".into()));
    c.insert("SuccessCount".into(), Tag::Int(3));
    c.insert("LastOutput".into(), Tag::String("[10:00:00] hi".into()));
    c.insert("LastExecution".into(), Tag::Long(42));
    let b = BaseCommand::load(&c);
    assert_eq!(
        (b.command.as_str(), b.success, b.track),
        ("say hi", 3, true)
    );
    assert_eq!(b.last_execution, 42);
    let mut out = Compound::new();
    b.save(&mut out);
    assert_eq!(out.get("TrackOutput"), Some(&Tag::Byte(1)));
    assert_eq!(out.get("UpdateLastExecution"), Some(&Tag::Byte(1)));
    assert_eq!(out.get("LastExecution"), Some(&Tag::Long(42)));
    assert!(out.contains_key("LastOutput"));
    // Without tracking the last output is neither read nor written.
    c.insert("TrackOutput".into(), Tag::Byte(0));
    let b = BaseCommand::load(&c);
    assert!(b.last_output.is_none());
    let mut out = Compound::new();
    b.save(&mut out);
    assert!(!out.contains_key("LastOutput"));
    // A new block keeps the defaults, automatic only for chains.
    let chain = cb::fresh_command_data(state("chain_command_block", "north", false));
    assert_eq!(chain.get("auto"), Some(&Tag::Byte(1)));
    let impulse = cb::fresh_command_data(state("command_block", "north", false));
    assert_eq!(impulse.get("auto"), Some(&Tag::Byte(0)));
}

#[test]
fn an_impulse_block_runs_once_a_tick_after_a_rising_edge() {
    let (mut s, _, y) = world("impulse");
    let at = [2, y, 0];
    let mark = [2, y + 2, 0];
    place(
        &mut s,
        at,
        state("command_block", "north", false),
        "setblock ~ ~2 ~ minecraft:stone",
    );
    set(&mut s, [3, y, 0], "redstone_block");
    // Power alone runs nothing yet, the block waits one tick.
    assert_eq!(name_at(&s, mark), "minecraft:air");
    assert!(ticks_until(&mut s, 3, |s| name_at(s, mark) == "minecraft:stone"));
    let b = saved(&s, at);
    assert_eq!(b.success, 1);
    assert!(b.last_execution > 0);
    // Staying powered runs nothing more.
    set(&mut s, mark, "air");
    assert!(!ticks_until(&mut s, 4, |s| name_at(s, mark) == "minecraft:stone"));
    // A new rising edge runs it again.
    set(&mut s, [3, y, 0], "air");
    s.tick();
    set(&mut s, [3, y, 0], "redstone_block");
    assert!(ticks_until(&mut s, 3, |s| name_at(s, mark) == "minecraft:stone"));
    // The comparator reads the success count.
    let st = state_at(&s.game, at);
    let signal = s
        .game
        .with_level(|l| magnetite_block::behaviour(st).analog_output(l, st, at));
    assert_eq!(signal, Some(1));
}

#[test]
fn chains_run_in_order_and_conditional_blocks_need_success() {
    let (mut s, _, y) = world("chain");
    let (a, b, c) = ([0, y, 2], [1, y, 2], [2, y, 2]);
    place(
        &mut s,
        a,
        state("command_block", "east", false),
        "kill @e[type=minecraft:cow]",
    );
    place(
        &mut s,
        b,
        state("chain_command_block", "east", true),
        "setblock ~ ~2 ~ minecraft:stone",
    );
    place(
        &mut s,
        c,
        state("chain_command_block", "east", false),
        "setblock ~ ~2 ~ minecraft:gold_block",
    );
    let up = |p: Pos| [p[0], p[1] + 2, p[2]];
    set(&mut s, [0, y, 3], "redstone_block");
    assert!(ticks_until(&mut s, 3, |s| name_at(s, up(c)) == "minecraft:gold_block"));
    // No cow died, so the conditional block behind the impulse block did not run.
    assert_eq!(saved(&s, a).success, 0);
    assert_eq!(name_at(&s, up(b)), "minecraft:air");
    assert_eq!(saved(&s, b).success, 0);
    assert_eq!(saved(&s, c).success, 1);

    // With a cow to kill the whole chain runs in the same tick.
    s.game
        .summon("minecraft:cow", [5.5, f64::from(y), 5.5])
        .expect("cow");
    set(&mut s, up(c), "air");
    set(&mut s, [0, y, 3], "air");
    s.tick();
    set(&mut s, [0, y, 3], "redstone_block");
    assert!(ticks_until(&mut s, 3, |s| name_at(s, up(b)) == "minecraft:stone"));
    assert_eq!(name_at(&s, up(c)), "minecraft:gold_block");
    assert_eq!(saved(&s, a).success, 1);
}

#[test]
fn the_chain_length_rule_stops_long_chains() {
    let (mut s, _, y) = world("length");
    s.game
        .run_command(None, "gamerule max_command_sequence_length 2");
    place(
        &mut s,
        [0, y, -2],
        state("command_block", "east", false),
        "",
    );
    for x in 1..=3 {
        let cmd = "setblock ~ ~2 ~ minecraft:stone";
        place(
            &mut s,
            [x, y, -2],
            state("chain_command_block", "east", false),
            cmd,
        );
    }
    set(&mut s, [0, y, -3], "redstone_block");
    assert!(ticks_until(&mut s, 3, |s| name_at(s, [2, y + 2, -2])
        == "minecraft:stone"));
    assert_eq!(name_at(&s, [1, y + 2, -2]), "minecraft:stone");
    assert_eq!(name_at(&s, [3, y + 2, -2]), "minecraft:air");
}

#[test]
fn a_repeating_block_from_setblock_data_runs_every_tick_with_its_output() {
    let (mut s, _, y) = world("repeat");
    let at = [-2, y, 0];
    s.game.run_command(
        None,
        &format!(
            "setblock {} {} {} minecraft:repeating_command_block{{auto:1b,Command:\"time query gametime\"}}",
            at[0], at[1], at[2]
        ),
    );
    assert!(ticks_until(&mut s, 3, |s| saved(s, at).success == 1));
    let first = saved(&s, at).last_execution;
    s.tick();
    let second = saved(&s, at);
    assert_eq!(
        second.last_execution,
        first + 1,
        "it ran again the next tick"
    );
    let out = second.last_output.expect("last output").plain_text();
    // The stamp is the local time of the server, like ZonedDateTime now.
    let stamp = |t: &str| -> Option<i64> {
        let t = t.strip_prefix('[')?.get(..8)?;
        let mut parts = t.split(':').map(|p| p.parse::<i64>().ok());
        Some(parts.next()?? * 3600 + parts.next()?? * 60 + parts.next()??)
    };
    let now = crate::logs::local_now();
    let local = i64::from(now.hour * 3600 + now.minute * 60 + now.second);
    let said = stamp(&out).expect("time stamped output");
    let off = (local - said).rem_euclid(86_400);
    assert!(off <= 5 || off >= 86_395, "stamp {out} is local time");
    // Turning the block off stops it.
    let d = data_mut(&mut s.game, at).expect("entity");
    d.insert("auto".into(), Tag::Byte(0));
    s.tick();
    s.tick();
    let stopped = saved(&s, at).last_execution;
    s.tick();
    assert_eq!(saved(&s, at).last_execution, stopped);
}

#[test]
fn operators_hear_of_block_commands_while_the_rule_allows() {
    let (mut s, pid, y) = world("output");
    op(&mut s, pid);
    let at = [0, y, -1];
    place(
        &mut s,
        at,
        state("command_block", "north", false),
        "time set 1000",
    );
    s.drain();
    set(&mut s, [1, y, -1], "redstone_block");
    assert!(ticks_until(&mut s, 3, |s| saved(s, at).success == 1));
    assert!(chat_keys(&mut s).iter().any(|k| k == "chat.type.admin"));
    assert!(saved(&s, at).last_output.is_some());

    s.game
        .run_command(None, "gamerule command_block_output false");
    set(&mut s, [1, y, -1], "air");
    s.tick();
    s.drain();
    set(&mut s, [1, y, -1], "redstone_block");
    let before = saved(&s, at).last_execution;
    assert!(ticks_until(&mut s, 3, |s| saved(s, at).last_execution > before));
    assert!(!chat_keys(&mut s).iter().any(|k| k == "chat.type.admin"));

    // The rule that turns command blocks off leaves the success at zero.
    s.game
        .run_command(None, "gamerule command_blocks_work false");
    set(&mut s, [1, y, -1], "air");
    s.tick();
    set(&mut s, [1, y, -1], "redstone_block");
    let before = saved(&s, at).last_execution;
    assert!(ticks_until(&mut s, 3, |s| saved(s, at).last_execution > before));
    assert_eq!(saved(&s, at).success, 0);
}

#[test]
fn the_set_packet_needs_an_operator_in_creative() {
    let (mut s, pid, y) = world("packet");
    let at = [-1, y, 1];
    place(&mut s, at, state("command_block", "south", false), "");
    let p = SetCommandBlock {
        pos: BlockPos {
            x: at[0],
            y: at[1],
            z: at[2],
        },
        command: "time query gametime".into(),
        mode: 1,
        flags: 1 | 4,
    };
    s.drain();
    apply(&mut s.game, Work::Edit(pid, p.clone()));
    assert!(chat_keys(&mut s).iter().any(|k| k == "advMode.notAllowed"));
    assert_eq!(saved(&s, at).command, "");

    op(&mut s, pid);
    s.game.run_command(None, "gamemode creative p0");
    s.drain();
    apply(&mut s.game, Work::Edit(pid, p));
    assert!(
        chat_keys(&mut s)
            .iter()
            .any(|k| k == "advMode.setCommand.success")
    );
    // The mode turned it into a repeating block facing the same way, automatic and running.
    assert_eq!(name_at(&s, at), "minecraft:repeating_command_block");
    let st = state_at(&s.game, at);
    assert_eq!(cb::command_facing(st), Dir::South);
    assert_eq!(saved(&s, at).command, "time query gametime");
    assert!(ticks_until(&mut s, 3, |s| saved(s, at).success == 1));
}

#[test]
fn a_command_block_minecart_runs_and_shows_its_output() {
    let (mut s, pid, y) = world("cart");
    let cart = s
        .game
        .summon("minecraft:command_block_minecart", [0.5, f64::from(y), 0.5])
        .expect("cart");
    op(&mut s, pid);
    s.game.run_command(None, "gamemode creative p0");
    let p = SetCommandMinecart {
        entity: cart,
        command: "time query gametime".into(),
        track_output: true,
    };
    apply(&mut s.game, Work::EditCart(pid, p));
    let meta = |s: &mut TestServer, i: u8| {
        s.game
            .entities
            .get(cart)
            .and_then(|e| e.meta.get(i).cloned())
    };
    use magnetite_data::entity_data::minecart_command_block as slots;
    use magnetite_protocol::types::MetaValue;
    assert_eq!(
        meta(&mut s, slots::DATA_ID_COMMAND_NAME.index),
        Some(MetaValue::String("time query gametime".into()))
    );
    perform_cart(&mut s.game, cart);
    let saved = match s.game.entities.get(cart).and_then(|e| e.ext()) {
        Some(Ext::Cart(c)) => BaseCommand::load(&c.command_block),
        _ => panic!("cart"),
    };
    assert_eq!(saved.success, 1);
    assert!(saved.last_output.is_some());
    // The same tick runs it only once.
    perform_cart(&mut s.game, cart);
    let shown = meta(&mut s, slots::DATA_ID_LAST_OUTPUT.index);
    assert!(matches!(shown, Some(MetaValue::Component(c)) if c.plain_text().starts_with('[')));
}

#[test]
fn searge_says_its_name() {
    let (mut s, _, y) = world("searge");
    let at = [1, y, 1];
    place(&mut s, at, state("command_block", "north", false), "Searge");
    assert!(perform_block(&mut s.game, at));
    let b = saved(&s, at);
    assert_eq!(b.success, 1);
    assert_eq!(
        b.last_output.map(|o| o.plain_text()),
        Some("#itzlipofutzli".to_owned())
    );
}

// Right clicks the top face of a block with the main hand, like a client, then runs a tick.
fn click(s: &mut TestServer, pid: i32, at: Pos) {
    let p = UseItemOn {
        hand: 0,
        pos: BlockPos {
            x: at[0],
            y: at[1],
            z: at[2],
        },
        face: 1,
        click_x: 0.5,
        click_y: 1.0,
        click_z: 0.5,
        inside: false,
        world_border: false,
        sequence: 1,
    };
    let bytes = p.to_bytes();
    let mut r = bytes.as_slice();
    let id = magnetite_protocol::read_varint(&mut r).expect("packet id");
    s.game.views[&pid]
        .link
        .inbound
        .push(Inbound::Other(id, r.to_vec()));
    s.tick();
}

fn feet(s: &mut TestServer, pid: i32) -> Pos {
    let p = s.game.entities.get(pid).map(|e| e.pos).expect("player");
    [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32]
}

#[test]
fn only_creative_operators_place_and_open_game_master_blocks() {
    let (mut s, pid, _) = world("gm");
    s.game.run_command(None, "gamemode creative p0");
    // The client confirmed the join teleport, so its clicks count.
    if let Some(p) = s.game.entities.get_mut(pid).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    let f = feet(&mut s, pid);
    let ground = [f[0] + 2, f[1] - 1, f[2]];
    let above = [ground[0], ground[1] + 1, ground[2]];
    for item in [
        "command_block",
        "structure_block",
        "jigsaw",
        "test_instance_block",
    ] {
        s.game.run_command(
            None,
            &format!("item replace entity p0 weapon.mainhand with minecraft:{item}"),
        );
        click(&mut s, pid, ground);
        assert_eq!(
            name_at(&s, above),
            "minecraft:air",
            "{item} needs an operator"
        );
    }
    op(&mut s, pid);
    s.game.run_command(
        None,
        "item replace entity p0 weapon.mainhand with minecraft:command_block",
    );
    click(&mut s, pid, ground);
    assert_eq!(name_at(&s, above), "minecraft:command_block");

    // The editor opens for the operator only, others pass.
    s.game.run_command(
        None,
        "item replace entity p0 weapon.mainhand with minecraft:air",
    );
    let opened = |s: &mut TestServer| {
        s.packets(0).iter().any(|p| {
            let mut r = p.as_slice();
            magnetite_protocol::read_varint(&mut r).ok() == Some(BlockEntityData::ID)
        })
    };
    s.drain();
    click(&mut s, pid, above);
    assert!(opened(&mut s), "an operator opens the editor");
    s.game.run_command(None, "deop p0");
    s.drain();
    click(&mut s, pid, above);
    assert!(
        !opened(&mut s),
        "a creative player without the level passes"
    );
}
