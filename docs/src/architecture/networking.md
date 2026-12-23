# Networking

Networking runs on its own tokio runtime. Tick threads never touch sockets.

## Pipeline

```text
inbound   socket → frame → AES-CFB8 decrypt → zlib inflate → decode → queue per connection
outbound  P7 build → encode once → compress once → shared bytes → encrypt per connection → socket
```

- Packets are decoded off the tick threads.
- P2 handles every movement packet of a tick in order.
- Encryption is AES-CFB8 with AES-NI. Compression uses zlib-rs, and each thread keeps one compressor and reuses it for every packet.

## Protocol states

| State | Work |
|---|---|
| Handshake | Protocol 779 check, connection id check, next state |
| Status | MOTD, version, player count, favicon |
| Login | X25519 key exchange, encryption, Mojang session check, compression |
| Configuration | Known packs, registry data, tags, enabled features, Code of Conduct, finish |
| Play | Join, chunks, movement, chat, keep-alive, everything else |

- Registry payloads and tags are sent exactly as vanilla builds them, from extracted data.
- The Code of Conduct screen is configurable and off by default.

## Scale

- **Broadcast once.** A broadcast packet is encoded and compressed once, then shared across connections. Only encryption is per connection.
- **Chunk cache.** Chunk packets are cached per chunk and invalidated on change.
- **Flow control.** Chunk send rate follows the client's chunk batch acknowledgements. One batch goes out until the client acknowledges the first one, and later at most ten wait for an answer. This keeps memory low when a client is slow or a plugin holds chunks back.
- **Batches.** A list of packets shared by many players, such as system chat lines, goes out as one batch through Link send_batch. Large packets in a shared batch are still compressed once. With a plugin tap on the connection, a batch is sent packet by packet.
- **Player chat.** A chat line is encoded once. Each receiver gets its own message index and last seen list around the shared bytes.
- **Bursts.** Everything a tick sends to one player goes to its connection as one burst. Small packets are copied into one buffer, while large ones stay shared and are still compressed once. Entity tracking encodes each update once and copies it to every viewer.
- **Bundles.** Each tick's updates for a player go out as one bundle.
- **Proxies.** Velocity modern forwarding and BungeeCord legacy forwarding. Backends behind a proxy run in offline mode, which also removes per-player encryption.

## Plugins and packets

- Rust packet listeners run on network threads. See [Rust packets](../rust-api/packets.md).
- Netty-based Java plugins get a per-player Channel facade with vanilla handler names. Frames pass through Java only for connections a plugin has hooked. This is compatibility tier C.
