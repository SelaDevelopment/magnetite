# hello-plugin

A sample native Rust plugin. It greets players, sets the join message, hides the quit message, filters chat, adds a command with tab completion, builds a platform with a block batch and runs a delayed task in a tile and in the global phase.

## Build

```sh
cargo build --release -p hello-plugin
```

Copy the library from `target/release` into the server's `plugins` folder. It is `hello_plugin.dll` on Windows and `libhello_plugin.so` on Linux.

See the [Rust plugin guide](../../docs/src/rust-api/getting-started.md) for the full API.
