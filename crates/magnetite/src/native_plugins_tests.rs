use super::*;
use crate::game::test_server::TestServer;
use magnetite_api::batch::{BatchFlags, BatchReport, BlockBatch};
use magnetite_api::command::{ArgumentType, CommandRegistry, argument, literal};
use magnetite_api::event::{EventPriority, EventRegistry};
use magnetite_api::plugin::PluginId;
use magnetite_api::world::{BlockPos, BlockState, WorldHandle};
use magnetite_protocol::Decode;

const PLUGIN: PluginId = PluginId::from_raw(1);

type Seen = Arc<Mutex<Vec<String>>>;

// Joins players and gives their entity ids.
fn join(s: &mut TestServer, n: usize) -> Vec<i32> {
    s.join(0, n, false);
    s.tick();
    let mut ids: Vec<i32> = s.game.views.keys().copied().collect();
    ids.sort_unstable();
    s.drain();
    ids
}

// A command that notes who ran it and answers with two lines.
fn echo(s: &TestServer) -> Seen {
    let seen = Seen::default();
    let note = seen.clone();
    let node = literal("echo")
        .alias("say2")
        .description("Repeats a word")
        .then(
            argument("word", ArgumentType::Word)
                .suggests(|_, _| vec!["alpha".into(), "beta".into(), "Alps".into()])
                .executes(move |cx| {
                    let who = cx.source();
                    let line =
                        format!("{:?} {} {}", who.kind(), who.name(), cx.get_string("word")?);
                    note.lock().push(line);
                    who.send_message(ApiComponent::text("one"));
                    who.send_message(ApiComponent::translatable("block.minecraft.stone", vec![]));
                    Ok(1)
                }),
        );
    let staff = literal("staff")
        .requires(|who| who.kind() != SourceKind::Player)
        .then(literal("on").alias("up").executes(|_| Ok(1)))
        .then(argument("yes", ArgumentType::Bool).executes(|_| Ok(1)))
        .then(argument("world", ArgumentType::World).executes(|_| Ok(1)));
    let cmds = s.game.native.as_loaded().cmds.clone();
    cmds.register(PLUGIN, node).expect("free label");
    cmds.register(PLUGIN, staff).expect("free label");
    seen
}

#[test]
fn text_survives_a_round_trip() {
    let c = ApiComponent::text("Rusty")
        .color(api_text::NamedColor::Gold)
        .bold(true)
        .hover(api_text::HoverEvent::ShowText(Box::new(
            ApiComponent::text("a pig"),
        )))
        .append(ApiComponent::translatable(
            "entity.minecraft.pig",
            vec![ApiComponent::keybind("key.jump")],
        ));
    assert_eq!(from_text(&to_text(&c)), c);
}

#[test]
fn the_console_runs_native_commands_in_a_tick_and_in_a_pause() {
    let mut s = TestServer::new("native-console");
    let seen = echo(&s);
    s.game.console.push("echo a".into());
    s.tick();
    s.game.console.push("/echo b".into());
    s.game.paused_tick();
    assert_eq!(*seen.lock(), ["Console Server a", "Console Server b"]);
}

#[test]
fn rcon_gets_the_replies_of_native_commands() {
    let mut s = TestServer::new("native-rcon");
    let seen = echo(&s);
    let peer = ([127, 0, 0, 1], 25575).into();
    assert_eq!(s.game.rcon_command("/echo a", peer), "one\nStone\n");
    assert_eq!(*seen.lock(), ["Remote Rcon a"]);
    let failed = s.game.rcon_command("echo", peer);
    assert!(failed.contains("usage: /echo <word>"), "{failed}");
}

#[test]
fn the_console_completes_native_commands() {
    let mut s = TestServer::new("native-complete");
    echo(&s);
    let mut done = |line: &str| s.game.console_suggest(line);
    assert_eq!(done("ech"), (0, vec!["echo".to_owned()]));
    assert_eq!(
        done("echo "),
        (5, vec!["alpha".into(), "Alps".into(), "beta".into()])
    );
    assert_eq!(done("echo al"), (5, vec!["alpha".into(), "Alps".into()]));
    assert_eq!(done("staff u").1, ["up"]);
    let (at, all) = done("staff ");
    assert_eq!(at, 6);
    for word in ["on", "up", "true", "false", "minecraft:the_nether"] {
        assert!(all.iter().any(|w| w == word), "{word} in {all:?}");
    }
}

#[test]
fn clients_see_only_the_native_commands_they_may_use() {
    let mut s = TestServer::new("native-tree");
    echo(&s);
    let id = join(&mut s, 1)[0];
    let bytes = s.game.command_tree(id, 0).expect("tree");
    let mut body = &bytes[..];
    magnetite_protocol::read_varint(&mut body).expect("id");
    let tree = Commands::decode(&mut body).expect("commands");
    let words: Vec<&str> = tree.nodes[tree.root as usize]
        .children
        .iter()
        .filter_map(|&c| match &tree.nodes[c as usize].kind {
            CommandNodeKind::Literal(l) => Some(l.as_str()),
            _ => None,
        })
        .collect();
    assert!(words.contains(&"echo") && words.contains(&"say2"));
    assert!(!words.contains(&"staff"));
}

#[test]
fn clients_hear_of_commands_that_come_and_go() {
    let mut s = TestServer::new("native-refresh");
    echo(&s);
    join(&mut s, 1);
    let lists = |s: &mut TestServer| {
        let id = <Commands as magnetite_protocol::Packet>::ID as u8;
        s.packets(0).iter().filter(|p| p[0] == id).count()
    };
    s.tick();
    assert_eq!(lists(&mut s), 0);
    let cmds = s.game.native.as_loaded().cmds.clone();
    assert!(cmds.unregister(PLUGIN, "echo"));
    s.tick();
    assert_eq!(lists(&mut s), 1);
}

#[test]
fn a_dispatched_line_and_help_reach_native_commands() {
    let mut s = TestServer::new("native-dispatch");
    let seen = echo(&s);
    let id = join(&mut s, 1)[0];
    for sender in [-1, id] {
        let mut w = magnetite_jvm::wire::WireWriter::new();
        w.int(sender).str("echo x");
        let bytes = w.finish();
        let mut r = magnetite_jvm::wire::WireReader::new(&bytes);
        s.game.host.queue_vanilla_command(&mut r).expect("known");
    }
    s.game.land_commands();
    assert_eq!(*seen.lock(), ["Console Server x", "Player p0 x"]);
    let (_, help) = s.game.run_console_capture("help echo");
    assert!(help.contains("/echo <word> Repeats a word"), "{help}");
}

fn events(s: &TestServer) -> EventRegistry {
    EventRegistry::new(s.game.native.as_loaded().bus.clone(), PLUGIN)
}

// The chat lines a player got.
fn lines(s: &mut TestServer, i: usize) -> Vec<String> {
    use magnetite_protocol::packets::play::SystemChat;
    let id = <SystemChat as magnetite_protocol::Packet>::ID as u8;
    let mut out = Vec::new();
    for p in s.packets(i).iter().filter(|p| p[0] == id) {
        let chat = SystemChat::decode(&mut &p[1..]).expect("chat");
        out.push(magnetite_command::lang::render(&chat.message));
    }
    out
}

#[test]
fn listeners_change_and_hide_join_and_quit_messages() {
    let mut s = TestServer::new("native-notices");
    let events = events(&s);
    let ends = Seen::default();
    let (joined, left) = (ends.clone(), ends.clone());
    let text = |m: &Option<ApiComponent>| m.as_ref().map(ApiComponent::plain_text);
    events
        .listen::<PlayerJoinEvent>(EventPriority::Normal, move |e, _| {
            let first = text(&e.join_message).expect("usual message");
            e.join_message = match e.player().name() {
                "p1" => Some(ApiComponent::text(format!("Hello, {first}"))),
                "p2" => Some(ApiComponent::text("")),
                _ => e.join_message.take(),
            };
        })
        .expect("listener");
    events
        .listen::<PlayerJoinEvent>(EventPriority::Monitor, move |e, _| {
            joined.lock().push(format!("{:?}", text(&e.join_message)));
        })
        .expect("listener");
    events
        .listen::<PlayerQuitEvent>(EventPriority::Normal, |e, _| {
            if e.player().name() == "p1" {
                e.quit_message = None;
            }
        })
        .expect("listener");
    events
        .listen::<PlayerQuitEvent>(EventPriority::Monitor, move |e, _| {
            left.lock().push(format!("{:?}", text(&e.quit_message)));
        })
        .expect("listener");
    s.join(0, 1, false);
    s.tick();
    assert_eq!(lines(&mut s, 0), ["p0 joined the game"]);
    s.join(1, 2, false);
    s.tick();
    assert_eq!(lines(&mut s, 0), ["Hello, p1 joined the game"]);
    let mut ids: Vec<i32> = s.game.views.keys().copied().collect();
    ids.sort_unstable();
    s.game.quit(ids[1]);
    s.game.quit(ids[2]);
    s.tick();
    assert_eq!(lines(&mut s, 0), ["p2 left the game"]);
    let some = |t: &str| format!("{:?}", Some(t));
    let all = [
        some("p0 joined the game"),
        some("Hello, p1 joined the game"),
        "None".into(),
        "None".into(),
        some("p2 left the game"),
    ];
    assert_eq!(*ends.lock(), all);
}

const HIGH: i32 = 100;

fn stone() -> BlockState {
    named("stone")
}

fn named(name: &str) -> BlockState {
    let id = magnetite_data::blocks::default_state(&format!("minecraft:{name}"));
    BlockState::from_id(id.expect("block"))
}

// A server with a loaded chunk and its overworld.
fn world(name: &str) -> (TestServer, WorldHandle) {
    let mut s = TestServer::new(name);
    s.game.ensure_chunk(magnetite_world::ChunkPos::new(0, 0));
    s.game.publish_worlds();
    s.game.native.as_loaded();
    let world = s.game.native.dyn_server.worlds().remove(0);
    (s, world)
}

fn column(world: &WorldHandle, x: i32, bottom: i32, top: i32) -> BlockBatch {
    let mut batch = BlockBatch::new(world.id());
    batch.fill(
        BlockPos::new(x, bottom, 1),
        BlockPos::new(x, top, 1),
        stone(),
    );
    batch
}

#[test]
fn a_batch_reports_in_the_main_window_after_it_landed() {
    let (mut s, world) = world("native-batch");
    let seen: Arc<Mutex<Vec<BatchReport>>> = Arc::default();
    let note = seen.clone();
    // The box leaves the world at the top and reaches a chunk that is not loaded.
    let mut batch = column(&world, 1, HIGH, 5000);
    batch.fill(
        BlockPos::new(15, HIGH, 2),
        BlockPos::new(16, HIGH, 2),
        stone(),
    );
    let batch = batch.on_complete(move |r| note.lock().push(r));
    let receipt = world.apply_batch(batch).expect("queued");
    assert_eq!(receipt.blocks, 5001 - HIGH as u64 + 2);
    s.game.land_batches(Duration::MAX);
    assert_eq!(s.game.bs([1, HIGH, 1]), stone().id());
    assert!(seen.lock().is_empty());
    s.game.finish_batches();
    let top = world.min_y() + world.height() as i32;
    let report = seen.lock()[0];
    assert_eq!(report.batch_id, receipt.batch_id);
    assert_eq!(report.blocks_changed, (top - HIGH) as u64 + 1);
    assert_eq!(report.blocks_skipped, (5001 - top) as u64 + 1);
    assert_eq!(report.chunks_touched, 1);
    let next = world
        .apply_batch(column(&world, 1, HIGH, HIGH))
        .expect("queued");
    assert_ne!(next.batch_id, receipt.batch_id);
}

#[test]
fn reads_and_single_blocks_follow_the_batches_that_wait() {
    let (mut s, world) = world("native-batch-order");
    let _main = s.game.native.enter(ExecutionContext::MainWindow);
    crate::world_access::bind(&s.game);
    let at = |y| BlockPos::new(3, y, 1);
    world
        .apply_batch(column(&world, 3, HIGH, HIGH + 2))
        .expect("queued");
    let glass = named("glass");
    let outcome = world.set_block(at(HIGH + 1), glass).expect("queued");
    assert_eq!(outcome, WriteOutcome::Deferred);
    let sides =
        |w: &WorldHandle| [HIGH, HIGH + 1, HIGH + 3].map(|y| w.block(at(y)).expect("loaded"));
    let wanted = [stone(), glass, BlockState::AIR];
    assert_eq!(sides(&world), wanted);
    let region = world
        .snapshot_region(at(HIGH), at(HIGH + 3))
        .expect("small");
    assert_eq!(region.get(at(HIGH + 1)), Some(glass));
    s.game.land_changes();
    s.game.land_batches(Duration::MAX);
    assert_eq!(sides(&world), wanted);
    crate::world_access::unbind();
}

#[test]
fn the_flags_of_a_batch_do_what_they_say() {
    let (mut s, world) = world("native-batch-flags");
    // A torch on a block falls when its ground goes and a chest drops what it holds.
    let mut land = |flags: BatchFlags, x: i32| {
        s.game.with_level(|level| {
            use magnetite_block::{Level, set_block};
            for (at, name) in [([0, 1], "stone"), ([1, 1], "torch"), ([0, 5], "chest")] {
                let pos = [x, HIGH + at[0], at[1]];
                set_block(level, pos, named(name).id(), magnetite_block::flags::ALL);
            }
            let mut held = vec![magnetite_protocol::types::ItemStack::empty(); 27];
            held[0] = magnetite_inventory::stack::make("minecraft:dirt", 3);
            let chest = level.block_entity_mut([x, HIGH, 5]).expect("chest");
            magnetite_inventory::furnace::write_items(&mut chest.data, &held);
        });
        let mut batch = BlockBatch::new(world.id()).with_flags(flags);
        for z in [1, 5] {
            batch.set(BlockPos::new(x, HIGH, z), BlockState::AIR);
        }
        let before = s.game.entities.len();
        world.apply_batch(batch).expect("queued");
        s.game.land_batches(Duration::MAX);
        let torch = s.game.bs([x, HIGH + 1, 1]) == named("torch").id();
        (torch, s.game.entities.len() - before)
    };
    let quiet = BatchFlags::NO_NEIGHBOR_UPDATES;
    // The fallen torch drops itself.
    assert_eq!(land(BatchFlags::empty(), 2), (false, 2));
    assert_eq!(land(quiet, 4), (true, 1));
    assert_eq!(land(quiet | BatchFlags::NO_DROPS, 6), (true, 0));
}
