# Commands in Rust plugins

Commands are Brigadier-style trees built from literal and argument nodes.

```rust
use magnetite_api::prelude::*;

fn register(ctx: &PluginContext) -> Result<()> {
    let home = literal("home")
        .description("Teleport home")
        .alias("h")
        .requires_permission("example.home")
        .executes(|cx| {
            let player = cx.player()?;
            player.send_message(Component::text("Going home")).ok();
            Ok(SINGLE_SUCCESS)
        })
        .then(literal("set").executes(|cx| {
            cx.source().send_message(Component::text("Home set"));
            Ok(SINGLE_SUCCESS)
        }))
        .then(
            argument("name", ArgumentType::Word)
                .suggests(|_source, partial| {
                    ["base", "farm"].iter().filter(|n| n.starts_with(partial)).map(|n| n.to_string()).collect()
                })
                .executes(|cx| {
                    let name = cx.get_string("name")?;
                    cx.source().send_message(Component::text(format!("Going to {name}")));
                    Ok(SINGLE_SUCCESS)
                }),
        );
    ctx.register_command(home)
}
```

Its usage string, from usage:

```text
home [set|<name>]
```

## Nodes

| Builder | Effect |
|---|---|
| literal, argument | Start a node |
| then | Add a child |
| executes | Make the node runnable |
| requires_permission | Hides and blocks the node for sources without the permission |
| requires | Hides and blocks the node for sources that fail the check |
| suggests | Tab completion for an argument. The server keeps the candidates that start with the typed text |
| description | Help text on the root node, shown by /help and in the help of Java plugins |
| alias | Another word for a literal node |

The root is registered under its name and under the plugin name as a prefix.

## Sources

| SourceKind | Who runs the command | player |
|---|---|---|
| Player | A player | The player |
| Console | The server console | None |
| Remote | The RCON console. Replies go back to the client | None |
| CommandBlock | A command block or a minecart with one | None |
| Plugin | A source a plugin made | Whatever the plugin gives |

- The console, RCON and command blocks have every permission. A player's permissions come from the permission system of the Java plugins. Without Java plugins operators have every permission and other players none.
- Players and the console get tab completion. The console completes names of commands, literals, worlds, booleans, players and what suggests gives.
- Java listeners see the line first through the command events of players, the console and RCON. They can change or cancel it.

## Argument types

| ArgumentType | Getter | Vanilla parser |
|---|---|---|
| Bool | get_bool | minecraft:bool |
| Integer, with optional bounds | get_int | minecraft:integer |
| Long | get_long | minecraft:long |
| Float, Double | get_double | minecraft:float, minecraft:double |
| Word, QuotableString, GreedyString | get_string | minecraft:word, minecraft:quoted_string, minecraft:greedy_string |
| Player, Players | get_players | minecraft:entity |
| Entity, Entities | get_entities | minecraft:entity |
| BlockPos | get_block_pos | minecraft:block_pos |
| Vec3 | get_vec3 | minecraft:vec3 |
| World | get_world | minecraft:dimension |
| Message | get_string | minecraft:message |

Getters return CommandError with kind Syntax when an argument is missing or has another type.

- Player and entity arguments take names, UUIDs and vanilla selectors with arguments, such as `@e[type=pig,limit=1,sort=nearest]`. Selectors need permission level 2 and resolve in the main window with the vanilla parser.
- Position filters keep a selector inside the source's world.

## Results

- An executor returns CommandResult: a success count or a CommandError.
- SINGLE_SUCCESS is 1, as in Brigadier.
- CommandError::new, syntax and permission build errors. The message is shown to the source.
- cx.player fails with a friendly error when the source is not a player.

## Where executors run

Executors run on the Server thread. Commands of players, the console and RCON run in P6. Command blocks and command block minecarts can run them too.

Executors must be Fn, Send and Sync.
