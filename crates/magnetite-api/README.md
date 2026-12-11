# magnetite-api

The public Rust plugin API for the Magnetite server.

- A plugin is a cdylib crate that implements Plugin and exports it with the magnetite_plugin macro.
- Behaviour lives in traits the server implements. Plain data types are concrete.
- Inside your lease, reads and writes are live.
- Outside it, reads see published state plus your own pending writes, and writes are deferred to P5.

```rust
use magnetite_api::prelude::*;

#[derive(Default)]
struct Greeter;

impl Plugin for Greeter {
    fn on_enable(&mut self, ctx: &PluginContext) -> Result<()> {
        ctx.events().listen::<PlayerJoinEvent>(EventPriority::Normal, |event, _cx| {
            let name = event.player().name().to_owned();
            event.join_message = Some(Component::text(format!("{name} joined")));
        })?;
        Ok(())
    }
}

magnetite_plugin!(Greeter);
```

The guide lives in the Magnetite Book under Rust plugin API.
