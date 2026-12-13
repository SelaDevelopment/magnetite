# hello-plugin

A sample native Rust plugin. It greets players, filters chat, adds a command and runs a repeating task.

## Build

```sh
cargo build --release -p hello-plugin
```

Copy the library from `target/release` into the server's `plugins` folder. It is `hello_plugin.dll` on Windows and `libhello_plugin.so` on Linux.

See the [Rust plugin guide](../../docs/src/rust-api/getting-started.md) for the full API.
