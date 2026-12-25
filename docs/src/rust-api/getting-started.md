# Getting started with Rust plugins

This page takes a native plugin for a Magnetite server from an empty crate to a running server.

## Create the crate

```sh
cargo new --lib hello-plugin
```

Cargo.toml:

```toml
[package]
name = "hello-plugin"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
magnetite-api = { path = "../magnetite/crates/magnetite-api" }
```

## Write the plugin

src/lib.rs:

```rust
use magnetite_api::prelude::*;

#[derive(Default)]
struct Hello;

impl Plugin for Hello {
    fn on_enable(&mut self, ctx: &PluginContext) -> Result<()> {
        ctx.logger().info("Hello enabled");
        ctx.events().listen::<PlayerJoinEvent>(EventPriority::Normal, |event, _cx| {
            let _ = event.player().send_message(Component::text("Welcome!"));
        })?;
        Ok(())
    }
}

magnetite_plugin!(Hello);
```

## Build and install

```sh
cargo build --release
```

Copy the library into the server's plugins directory:

| OS | File |
|---|---|
| Windows | hello_plugin.dll |
| Linux | libhello_plugin.so |
| macOS | libhello_plugin.dylib |

## The export macro

```rust,ignore
magnetite_plugin!(Hello);
magnetite_plugin!(Hello, descriptor = DESCRIPTOR);
magnetite_plugin!(Hello, descriptor = DESCRIPTOR, constructor = Hello::new(42));
```

- Without a descriptor, name, version, description and authors come from Cargo metadata.
- Without a constructor, Default builds the plugin.
- Use one invocation per library.

A descriptor is built with const methods:

```rust,ignore
const DESCRIPTOR: PluginDescriptor = PluginDescriptor::new("Hello", "1.0.0")
    .description("Greets players")
    .authors("Alice, Bob")
    .soft_depend(&["Permissions"]);
```

Exported symbols, also listed in plugin::symbols:

```text
__MAGNETITE_PLUGIN_ABI          static AbiStamp, read first
__MAGNETITE_PLUGIN_DESCRIPTOR   static PluginDescriptor
__magnetite_plugin_memory       takes the memory functions of the server
__magnetite_plugin_create       builds the boxed plugin or gives the error of its constructor
```

## ABI lock

The loader checks the ABI stamp first. It is a repr(C) struct with magic bytes, API version, API revision, rustc version and ABI_HASH. Its layout never depends on the compiler, so a mismatch always gets a clear message, for example a plugin built with another rustc. Only then is the descriptor read.

- ABI_HASH covers the crate version, API_REVISION and the rustc version.
- Events are matched by name, type path and size, not by TypeId, because the plugin and the server each hold their own copy of magnetite-api.
- Dependencies and load order follow the descriptor. A missing required plugin refuses the dependent one.

## Enabling

Native plugins load when `native_plugins = true` in magnetite.toml, which is the default. The sample plugin in examples/hello-plugin uses events, commands, a block batch, scheduled tasks and a packet listener.

## Rules

- Use the server's exact toolchain and magnetite-api source.
- Do not set a global allocator. The magnetite_plugin macro sets one that uses the memory of the server.
- Deny unsafe_code instead of forbidding it. The macro allows it on its exported items.
- Log with ctx.logger. Global tracing or log subscribers do not cross the library boundary.
- A panic in on_load or on_enable disables the plugin. A panic in a listener is logged and a panicking task is cancelled, and the plugin stays enabled. A panicking command fails with an error and the plugin stays enabled.
- Keep the default `panic = "unwind"`. With `panic = "abort"` any panic of the plugin ends the whole server.
