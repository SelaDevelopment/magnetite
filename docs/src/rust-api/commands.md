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
| requires_permission | Hides and blocks the node for sources without the permission. Only operators have it for now |
| requires | Blocks the node for sources that fail the check, without hiding it |
| suggests | Tab completion for an argument. Not used yet |
| description, alias | Help text and aliases, on the root node. The help text is not shown yet |
| affinity | Where executors run, on the root node. Has no effect yet |

The root is registered under its name and under the plugin name as a prefix.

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

Executors run on the Server thread. Players, command blocks and command block minecarts can run these commands. The console and RCON do not reach them yet.

Executors must be Fn, Send and Sync.
