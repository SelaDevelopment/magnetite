# Lifecycle of a Rust plugin

The server calls a Rust plugin when it loads, when it is enabled and when it is disabled.

## Hooks

| Hook | When | Thread | Typical work |
|---|---|---|---|
| on_load | After loading, before any plugin is enabled | Server thread | Read config, check dependencies |
| on_enable | Startup or after worlds load, per LoadOrder | Server thread | Register listeners, commands, tasks |
| on_disable | Shutdown or unload | Server thread | Save state, flush files |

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
| LoadOrder::Startup | Enabled before worlds load |
| LoadOrder::PostWorld | Enabled after worlds load. The default. |
| depend | These plugins load first. Missing ones stop this plugin from loading. |
| soft_depend | These plugins load first when present |
| load_before | This plugin loads before the listed ones |

Names in these lists may be Rust or Java plugins.

## What the server cleans up

On disable, after on_disable returns:

- all listeners, including packet listeners
- all scheduled tasks
- all registered commands

## Errors

- An error from on_load or on_enable disables the plugin and logs the error.
- A panic in a hook, listener or task is caught. The plugin is disabled and the panic logged.
- New registrations after disable fail with Error::PluginDisabled.

## The context

PluginContext is cheap to clone and safe to store:

| Method | Gives |
|---|---|
| server | The Server facade |
| logger | Plugin logger |
| data_dir | Plugin data folder |
| events | Typed event registry |
| tile_scheduler, entity_scheduler, global_scheduler, main_window_scheduler, async_scheduler | Schedulers bound to this plugin |
| register_command | Command registration |
| listen_packets | Packet hooks |
| load_config | Typed config from config.toml |
