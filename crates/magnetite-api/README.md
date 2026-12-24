# magnetite-api

The public Rust plugin API for the Magnetite server.

- A plugin is a cdylib crate that implements Plugin and exports it with the magnetite_plugin macro.
- Behaviour lives in traits the server implements. Plain data types are concrete.
- In a tile or entity task, reads inside your lease are live and block writes there apply at once.
- Other writes are deferred, and your own reads see them.
- Commands of a plugin work for players, the console, RCON and command blocks.

```rust
use magnetite_api::prelude::*;

#[derive(Default)]
struct Greeter;

impl Plugin for Greeter {
    fn on_enable(&mut self, ctx: &PluginContext) -> Result<()> {
        ctx.events().listen::<PlayerJoinEvent>(EventPriority::Normal, |event, _cx| {
            let _ = event.player().send_message(Component::text("Welcome!"));
        })?;
        Ok(())
    }
}

magnetite_plugin!(Greeter);
```

The guide lives in the Magnetite Book under Rust plugin API.
