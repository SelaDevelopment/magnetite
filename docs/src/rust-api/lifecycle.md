# Lifecycle of a Rust plugin

The server calls a Rust plugin when it loads, when it is enabled and when it is disabled.

## Hooks

| Hook | When | Thread | Typical work |
|---|---|---|---|
| on_load | Right before on_enable of the same plugin | Server thread | Read config, check dependencies |
| on_enable | At server start before the Java plugins, in the order LoadOrder and the dependencies give | Server thread | Register listeners, commands, tasks |
| on_disable | Shutdown | Server thread | Save state, flush files |

Only on_enable is required.

```rust
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use magnetite_api::prelude::*;

#[derive(Default)]
struct Stats {
    joins: Arc<AtomicU64>,
}

impl Plugin for Stats {
    fn on_load(&mut self, ctx: &PluginContext) -> Result<()> {
        ctx.logger().info(format!("loading {}", ctx.descriptor().version));
        Ok(())
    }

    fn on_enable(&mut self, ctx: &PluginContext) -> Result<()> {
        let joins = self.joins.clone();
        ctx.events().listen::<PlayerJoinEvent>(EventPriority::Monitor, move |_event, _cx| {
            joins.fetch_add(1, Ordering::Relaxed);
        })?;
        Ok(())
    }

    fn on_disable(&mut self, ctx: &PluginContext) -> Result<()> {
        let joins = self.joins.load(Ordering::Relaxed);
        ctx.logger().info(format!("{joins} joins this session"));
        Ok(())
    }
}
```

## Load order

| Setting | Effect |
|---|---|
| LoadOrder::Startup | Enabled before the other plugins |
| LoadOrder::PostWorld | Enabled after the Startup plugins. The default. |
| depend | These plugins load first. Missing ones stop this plugin from loading. |
| soft_depend | These plugins load first when present |
| load_before | This plugin loads before the listed ones |

Names in these lists are Rust plugins. All of them load before the Java plugins.

## What the server cleans up

On disable, after on_disable returns, and when on_load or on_enable fails:

- all event listeners
- all scheduled tasks
- all registered commands
- all packet listeners

## Errors

- An error from on_load or on_enable disables the plugin and logs the error.
- A panic in on_load or on_enable disables the plugin. A panic in a listener is logged and a panicking task is cancelled, and the plugin stays enabled. A panicking command fails with an error and the plugin stays enabled.
- A panic ends in the plugin, because the macro and the API catch it there and hand the server its message. Threads the plugin starts itself are its own matter.

## The context

PluginContext is cheap to clone and safe to store:

| Method | Gives |
|---|---|
| id, descriptor | Plugin id and metadata |
| server | The Server facade |
| logger | Plugin logger |
| data_dir | Plugin data folder |
| events | Typed event registry |
| tile_scheduler, entity_scheduler, global_scheduler, main_window_scheduler, async_scheduler | Schedulers bound to this plugin |
| register_command | Command registration |
| listen_packets | Packet hooks |
| load_config | Typed config from config.toml |
