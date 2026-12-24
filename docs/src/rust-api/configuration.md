# Configuration of Rust plugins

Plugins keep typed settings in config.toml inside their data folder.

```rust
use magnetite_api::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    greeting: String,
    spawn_radius: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { greeting: "Welcome!".into(), spawn_radius: 16 }
    }
}

fn load(ctx: &PluginContext) -> Result<Settings> {
    let settings: Settings = ctx.load_config()?;
    ctx.logger().info(format!("radius {}", settings.spawn_radius));
    Ok(settings)
}
```

- The first call writes the defaults to config.toml and returns them.
- Later calls parse the file. With serde default, missing keys fall back to Default.
- Parse errors name the file, line and column.

The plugin crate needs serde with the derive feature.

## The config module

| Function | Does |
|---|---|
| load | Parse a TOML file |
| load_or_create | Parse, or write and return defaults when the file is missing |
| save | Write a value as pretty TOML, creating folders |
| from_toml_str | Parse TOML text |
| to_toml_string | Format a value as pretty TOML |

Errors are ConfigError: Io, Parse or Serialize. They convert into Error::Config.

## Server settings

server.settings returns ServerSettings: max players, online mode, view and simulation distance, MOTD and tile geometry. It is read only and shows changes that commands and plugins made since the last tick.
