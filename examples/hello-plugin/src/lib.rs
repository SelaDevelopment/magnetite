// Example native plugin.
#![deny(unsafe_code)]

use magnetite_api::packet::{ConnectionState, PacketDirection, PacketEvent, PacketFilter};
use magnetite_api::plugin::Logger;
use magnetite_api::prelude::*;
use magnetite_api::scheduler::TileScheduler;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Default)]
struct Hello {
    chats: Arc<AtomicU32>,
    packets: Arc<AtomicU32>,
    hits: Arc<AtomicU32>,
    hit_world: Arc<AtomicU32>,
}

fn fail(e: Error) -> CommandError {
    CommandError::new(e.to_string())
}

// The world and location of the player running a command.
fn here(c: &CommandContext<'_>) -> std::result::Result<(WorldHandle, Location), CommandError> {
    let at = c.player()?.location().map_err(fail)?;
    let world = c
        .server()
        .world(at.world)
        .ok_or_else(|| CommandError::new("no world"))?;
    Ok((world, at))
}

// The mob closest to the player running a command.
fn nearest_mob(c: &CommandContext<'_>) -> std::result::Result<EntityHandle, CommandError> {
    let (world, at) = here(c)?;
    let dist = |e: &EntityHandle| {
        e.location()
            .map_or(f64::MAX, |l| l.position.distance_squared(at.position))
    };
    world
        .entities_near(at.position, 32.0)
        .into_iter()
        .filter(|e| e.entity_type().path() != "player")
        .min_by(|a, b| dist(a).total_cmp(&dist(b)))
        .ok_or_else(|| CommandError::new("no mob near"))
}

// Spawns, names, moves and pushes mobs.
fn mob_command() -> CommandNode {
    literal("mob")
        .then(
            literal("spawn").then(argument("name", ArgumentType::Word).executes(|c| {
                let (world, at) = here(c)?;
                let name = c.get_string("name")?.to_owned();
                let spot = Location {
                    position: at.position + Vec3::new(2.0, 0.0, 0.0),
                    ..at
                };
                let pig = world
                    .spawn_entity(&Key::minecraft("pig"), spot)
                    .map_err(fail)?;
                // Setters on an embryo apply before it appears.
                let _ = pig
                    .set_custom_name(Some(Component::text(name)))
                    .map_err(fail)?;
                c.source().send_message(Component::text(format!(
                    "spawned embryo {} in world {}",
                    pig.is_embryo(),
                    world.id().raw()
                )));
                Ok(SINGLE_SUCCESS)
            })),
        )
        .then(
            literal("name").then(argument("name", ArgumentType::Word).executes(|c| {
                let name = c.get_string("name")?.to_owned();
                let _ = nearest_mob(c)?
                    .set_custom_name(Some(Component::text(name)))
                    .map_err(fail)?;
                c.source().send_message(Component::text("named"));
                Ok(SINGLE_SUCCESS)
            })),
        )
        .then(
            literal("tp").then(argument("to", ArgumentType::Vec3).executes(|c| {
                let (_, at) = here(c)?;
                let to = Location {
                    position: c.get_vec3("to")?,
                    ..at
                };
                let _ = nearest_mob(c)?.teleport(to).map_err(fail)?;
                c.source().send_message(Component::text("teleported"));
                Ok(SINGLE_SUCCESS)
            })),
        )
        .then(
            literal("vel").then(argument("v", ArgumentType::Vec3).executes(|c| {
                let v = c.get_vec3("v")?;
                let mob = nearest_mob(c)?;
                let _ = mob.set_velocity(v).map_err(fail)?;
                let read = mob.velocity().map_err(fail)?;
                c.source()
                    .send_message(Component::text(format!("pushed, vy {:.2}", read.y)));
                Ok(SINGLE_SUCCESS)
            })),
        )
        .then(literal("home").executes(|c| {
            let mob = nearest_mob(c)?;
            let spawn = c
                .server()
                .world(WorldId::from_raw(0))
                .ok_or_else(|| CommandError::new("no overworld"))?
                .spawn_location();
            let _ = mob.teleport(spawn).map_err(fail)?;
            c.source().send_message(Component::text("sent home"));
            Ok(SINGLE_SUCCESS)
        }))
        .then(literal("info").executes(|c| {
            let mob = nearest_mob(c)?;
            let l = mob.location().map_err(fail)?;
            let name = mob
                .custom_name()
                .map_err(fail)?
                .map_or_else(|| "none".to_owned(), |n| n.plain_text());
            let p = l.position;
            c.source().send_message(Component::text(format!(
                "mob {} world {} at {:.1} {:.1} {:.1} name {name}",
                mob.entity_type(),
                l.world.raw(),
                p.x,
                p.y,
                p.z
            )));
            Ok(SINGLE_SUCCESS)
        }))
}

// Builds a glowing platform at the height of the argument in the first world.
fn build_command(log: Logger) -> CommandNode {
    let height = ArgumentType::Integer {
        min: Some(-60),
        max: Some(300),
    };
    literal("build").then(argument("y", height).executes(move |c| {
        let y = c.get_int("y")?;
        let world = c
            .server()
            .world(WorldId::from_raw(0))
            .ok_or_else(|| CommandError::new("no world"))?;
        let glow = c.server().blocks().parse("minecraft:glowstone");
        let mut batch = BlockBatch::new(world.id());
        batch.fill(
            BlockPos::new(0, y, 0),
            BlockPos::new(15, y, 15),
            glow.map_err(fail)?,
        );
        let log = log.clone();
        // Nothing around it has to know and the light may take a moment.
        let batch = batch
            .with_flags(BatchFlags::NO_NEIGHBOR_UPDATES | BatchFlags::DEFER_LIGHTING)
            .on_complete(move |r| {
                log.info(format!(
                    "changed {} blocks in {} chunks and skipped {}",
                    r.blocks_changed, r.chunks_touched, r.blocks_skipped
                ));
            });
        let receipt = world.apply_batch(batch).map_err(fail)?;
        c.source().send_message(Component::text(format!(
            "building {} blocks",
            receipt.blocks
        )));
        Ok(SINGLE_SUCCESS)
    }))
}

// Moves the player between worlds and looks around wherever it is.
fn world_commands(node: CommandNode, tiles: TileScheduler) -> CommandNode {
    node.then(literal("travel").executes(|c| {
        let to = Location::new(WorldId::from_raw(1), 0.5, 128.0, 0.5);
        let _ = c.player()?.teleport(to).map_err(fail)?;
        c.source()
            .send_message(Component::text("off to the nether"));
        Ok(SINGLE_SUCCESS)
    }))
    .then(literal("where").executes(|c| {
        let (world, at) = here(c)?;
        let p = at.position;
        c.source().send_message(Component::text(format!(
            "in {} at {:.1} {:.1} {:.1}, players here {}",
            world.key(),
            p.x,
            p.y,
            p.z,
            world.players().len()
        )));
        Ok(SINGLE_SUCCESS)
    }))
    .then(literal("pigs").executes(|c| {
        let count = |w: u32| {
            c.server().world(WorldId::from_raw(w)).map_or(0, |world| {
                world
                    .entities_near(Vec3::ZERO, f64::INFINITY)
                    .iter()
                    .filter(|e| e.entity_type().path() == "pig")
                    .count()
            })
        };
        c.source().send_message(Component::text(format!(
            "pigs per world {} {} {}",
            count(0),
            count(1),
            count(2)
        )));
        Ok(SINGLE_SUCCESS)
    }))
    .then(
        literal("pick").then(argument("targets", ArgumentType::Entities).executes(|c| {
            // Vanilla selectors with arguments.
            let found = c.get_entities("targets")?;
            let kinds: Vec<String> = found.iter().map(|e| e.entity_type().to_string()).collect();
            c.source().send_message(Component::text(format!(
                "picked {}: {}",
                found.len(),
                kinds.join(" ")
            )));
            Ok(found.len() as i32)
        })),
    )
    .then(literal("mark").executes(|c| {
        // A write reads back before it applies.
        let (world, at) = here(c)?;
        let pos = at.block_pos().offset(0, 3, 0);
        let obsidian = c
            .server()
            .blocks()
            .parse("minecraft:obsidian")
            .map_err(fail)?;
        let outcome = world.set_block(pos, obsidian).map_err(fail)?;
        let read = world.block(pos).map_err(fail)?;
        let name = c.server().blocks().describe(read).unwrap_or_default();
        c.source()
            .send_message(Component::text(format!("mark {outcome:?} reads {name}")));
        Ok(SINGLE_SUCCESS)
    }))
    .then(literal("below").executes(|c| {
        let (world, at) = here(c)?;
        let state = world.block(at.block_pos().offset(0, -1, 0)).map_err(fail)?;
        let name = c.server().blocks().describe(state).unwrap_or_default();
        c.source()
            .send_message(Component::text(format!("below is {name}")));
        Ok(SINGLE_SUCCESS)
    }))
    .then(literal("lease").executes(move |c| {
        // A tile task in the world of the player writes a block of its own lease.
        let (world, at) = here(c)?;
        let pos = at.block_pos().offset(0, 2, 0);
        let id = world.id();
        tiles
            .run(id, pos.chunk(), move |cx| {
                let server = cx.server();
                let stone = server.blocks().parse("minecraft:glowstone");
                let ok = match (server.world(id), stone) {
                    (Some(w), Ok(s)) => w.set_block_in_lease(pos, s).is_ok(),
                    _ => false,
                };
                let world = match cx.execution() {
                    ExecutionContext::Tile { tile, .. } => i64::from(tile.world.raw()),
                    _ => -1,
                };
                server.broadcast(&Component::text(format!(
                    "lease task in world {world} wrote {ok}"
                )));
            })
            .map_err(fail)?;
        Ok(SINGLE_SUCCESS)
    }))
}

impl Plugin for Hello {
    fn on_enable(&mut self, ctx: &PluginContext) -> Result<()> {
        let events = ctx.events();

        // Greet players when they join and tell everyone in green.
        events.listen::<PlayerJoinEvent>(EventPriority::Normal, |event, _cx| {
            let _ = event
                .player()
                .send_message(Component::text("Welcome, the Rust plugin is running"));
            let line = format!("{} is here", event.player().name());
            event.join_message = Some(Component::text(line).color(NamedColor::Green));
        })?;
        // Nobody hears about players who leave.
        events.listen::<PlayerQuitEvent>(EventPriority::Normal, |event, _cx| {
            event.quit_message = None;
        })?;

        // Cancel lines with a banned word and clean up another one. Lowest runs first.
        let chats = self.chats.clone();
        events.listen::<PlayerChatEvent>(EventPriority::Lowest, move |event, _cx| {
            if event.message.contains("badword") {
                event.cancel();
            } else {
                event.message = event.message.replace("heck", "h***");
            }
        })?;
        // A monitor sees the final result and does not change it.
        events.listen::<PlayerChatEvent>(
            ListenerOptions::new(EventPriority::Monitor).ignore_cancelled(true),
            move |_event, _cx| {
                chats.fetch_add(1, Ordering::Relaxed);
            },
        )?;

        // Count damage to any entity. A monitor sees the final amount.
        let hits = self.hits.clone();
        let hit_world = self.hit_world.clone();
        events.listen::<EntityDamageEvent>(EventPriority::Monitor, move |event, _cx| {
            hits.fetch_add(1, Ordering::Relaxed);
            if let Ok(l) = event.entity().location() {
                hit_world.store(l.world.raw(), Ordering::Relaxed);
            }
        })?;

        // Keep the bottom of the world intact.
        events.listen::<BlockBreakEvent>(EventPriority::High, |event, _cx| {
            if event.pos().y <= -60 {
                event.cancel();
            }
        })?;

        // Count the packets clients send in the play state. Listeners can also cancel or replace them.
        let packets = self.packets.clone();
        ctx.listen_packets(
            PacketFilter::serverbound(ConnectionState::Play),
            move |_event: &mut PacketEvent<'_>| {
                packets.fetch_add(1, Ordering::Relaxed);
            },
        )?;

        // A command with an argument.
        let chats = self.chats.clone();
        let packets = self.packets.clone();
        let hits = self.hits.clone();
        let hit_world = self.hit_world.clone();
        let root = world_commands(literal("hello"), ctx.tile_scheduler())
            .then(mob_command())
            .then(build_command(ctx.logger().clone()));
        ctx.register_command(
            root.description("Says hello")
                .then(
                    argument("name", ArgumentType::Word)
                        .suggests(|_, _| vec!["world".into(), "everyone".into()])
                        .executes(|c| {
                            let name = c.get_string("name")?.to_owned();
                            c.source()
                                .send_message(Component::text(format!("Hello, {name}!")));
                            Ok(SINGLE_SUCCESS)
                        }),
                )
                .then(literal("packets").executes(move |c| {
                    let n = packets.load(Ordering::Relaxed);
                    c.source().send_message(Component::text(if n > 0 {
                        "packets are seen".to_owned()
                    } else {
                        "no packets seen".to_owned()
                    }));
                    Ok(SINGLE_SUCCESS)
                }))
                .then(
                    literal("state").then(argument("block", ArgumentType::Word).executes(|c| {
                        let spec = c.get_string("block")?.to_owned();
                        let blocks = c.server().blocks();
                        let state = blocks
                            .parse(&spec)
                            .map_err(|e| CommandError::new(e.to_string()))?;
                        let name = blocks.describe(state).unwrap_or_default();
                        c.source().send_message(Component::text(format!(
                            "{name} is state {}",
                            state.id()
                        )));
                        Ok(SINGLE_SUCCESS)
                    })),
                )
                .then(literal("world").executes(|c| {
                    let worlds = c.server().worlds();
                    let key = worlds
                        .first()
                        .map(|w| w.key().to_string())
                        .unwrap_or_default();
                    c.source().send_message(Component::text(format!(
                        "{} world, first is {key}",
                        worlds.len()
                    )));
                    Ok(worlds.len() as i32)
                }))
                .then(literal("damage").executes(move |c| {
                    let n = hits.load(Ordering::Relaxed);
                    let w = hit_world.load(Ordering::Relaxed);
                    c.source().send_message(Component::text(format!(
                        "damage events {n}, last in world {w}"
                    )));
                    Ok(n as i32)
                }))
                .then(literal("packetid").executes(|c| {
                    let id = c.server().packets().packet_id(
                        ConnectionState::Play,
                        PacketDirection::Serverbound,
                        &Key::minecraft("chat"),
                    );
                    c.source()
                        .send_message(Component::text(format!("chat packet id {id:?}")));
                    Ok(SINGLE_SUCCESS)
                }))
                .then(literal("spawn").executes(|c| {
                    let player = c.player()?;
                    let at = player
                        .location()
                        .map_err(|e| CommandError::new(e.to_string()))?;
                    let world = c
                        .server()
                        .world(at.world)
                        .ok_or_else(|| CommandError::new("no world"))?;
                    world
                        .spawn_entity(&Key::minecraft("pig"), at)
                        .map_err(|e| CommandError::new(e.to_string()))?;
                    Ok(SINGLE_SUCCESS)
                }))
                .then(literal("near").executes(|c| {
                    let player = c.player()?;
                    let at = player
                        .location()
                        .map_err(|e| CommandError::new(e.to_string()))?;
                    let world = c
                        .server()
                        .world(at.world)
                        .ok_or_else(|| CommandError::new("no world"))?;
                    let n = world.entities_near(at.position, 20.0).len();
                    let pigs = world
                        .entities_near(at.position, 20.0)
                        .iter()
                        .filter(|e| e.entity_type().path() == "pig")
                        .count();
                    c.source().send_message(Component::text(format!(
                        "near {n}, pigs {pigs}, players {}",
                        world.players().len()
                    )));
                    Ok(SINGLE_SUCCESS)
                }))
                .then(literal("block").executes(|c| {
                    let world = c
                        .server()
                        .world(WorldId::from_raw(0))
                        .ok_or_else(|| CommandError::new("no world"))?;
                    let state = world
                        .block(BlockPos::new(0, 100, 0))
                        .map_err(|e| CommandError::new(e.to_string()))?;
                    let name = c.server().blocks().describe(state).unwrap_or_default();
                    c.source()
                        .send_message(Component::text(format!("block is {name}")));
                    Ok(SINGLE_SUCCESS)
                }))
                .then(literal("count").executes(move |c| {
                    let n = chats.load(Ordering::Relaxed);
                    c.source()
                        .send_message(Component::text(format!("{n} chat lines so far")));
                    Ok(n as i32)
                })),
        )?;

        // A task in the tile of chunk 0 0.
        ctx.tile_scheduler().run_delayed(
            WorldId::from_raw(0),
            ChunkPos::new(0, 0),
            Ticks::new(30),
            |cx| {
                let inside = matches!(cx.execution(), ExecutionContext::Tile { .. });
                // Write a block of this tile right away.
                let server = cx.server();
                if let (Some(world), Ok(stone)) = (
                    server.world(WorldId::from_raw(0)),
                    server.blocks().parse("minecraft:stone"),
                ) {
                    let _ = world.set_block_in_lease(BlockPos::new(0, 100, 0), stone);
                }
                cx.server().broadcast(&Component::text(format!(
                    "The Rust plugin tile task ran, inside a tile: {inside}"
                )));
            },
        )?;

        // A task in the global phase.
        ctx.global_scheduler().run_delayed(Ticks::new(40), |cx| {
            cx.server()
                .broadcast(&Component::text("The Rust plugin task ran"));
        })?;
        ctx.logger().info("Hello plugin enabled");
        Ok(())
    }
}

magnetite_plugin!(Hello);
