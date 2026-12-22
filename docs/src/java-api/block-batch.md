# BlockBatch in the Java API

> **Not available yet.** magnetite-api holds only the interfaces. The server does not provide them, so on Magnetite too Magnetite.find() is empty and Magnetite.server() throws IllegalStateException. This page describes the plan. Java plugins use the Paper API today.

BlockBatch is how World editing plugins get native speed. You describe the edit in Java; Rust applies it in P5 Commit with no per-block Java calls.

## Why it is fast

| Path | Per block cost |
|---|---|
| Block.setType in a loop | a Java to Rust call, event checks, a lease check |
| BlockBatch | a few bytes in a native buffer, applied in bulk by Rust |

- Fills are stored as boxes, not expanded block by block.
- P5 holds a whole-world lease, so the batch can span any number of tiles.
- Palette writes, heightmaps, chunk packet invalidation and relighting are all batched.

## Lifecycle

1. MagnetiteServer.blockBatch(world) creates an empty batch. Any thread may do this.
2. Add writes with set and fill on one thread. Later writes to the same block win.
3. apply() submits it for the next P5 Commit.
4. The future completes on the Server thread in P6 of the tick that applied the last block.

## Options

| Method | Default | Effect |
|---|---|---|
| physics(boolean) | false | true sends neighbor block updates like a normal block change with physics |
| lighting(LightingMode) | DEFERRED | when changed blocks are relit |

| LightingMode | Behavior |
|---|---|
| IMMEDIATE | relight in P5 before publish. Slowest, never stale |
| DEFERRED | relight on the lighting pool. Clients get light updates when done |
| NONE | no relight. You fix lighting yourself |

## Example

```java
BlockData stone = Material.STONE.createBlockData();
BlockData glass = Material.GLASS.createBlockData();

BlockBatch batch = Magnetite.server().blockBatch(world)
        .fill(0, 64, 0, 255, 64, 255, stone)
        .fill(0, 65, 0, 255, 70, 255, Material.AIR.createBlockData())
        .physics(false)
        .lighting(LightingMode.DEFERRED);

for (int x = 0; x < 256; x += 16) {
    batch.set(x, 65, 0, glass);
}

sender.sendMessage("Queued " + batch.size() + " block writes");

batch.apply().thenAccept(result -> sender.sendMessage(
        "Changed " + result.changed() + " of " + result.requested()
        + " blocks over " + result.ticks() + " ticks, "
        + result.skippedUnloaded() + " skipped"));
```

The callback runs on the Server thread in P6, so it may call any Bukkit API.

## BatchResult

| Field | Meaning |
|---|---|
| firstTick | tick whose P5 applied the first block |
| ticks | P5 phases used, at least 1 |
| requested | block writes in the batch |
| changed | writes that changed the block state |
| skippedUnloaded | writes dropped because the chunk was not loaded |
| unchanged() | writes that found the same state already there |
| applyNanos | native apply time |

## Rules

- No Bukkit events fire. BlockPlaceEvent, BlockPhysicsEvent and protection plugin checks do not see batch writes. Check permissions before you build the batch.
- Unloaded chunks are skipped, never loaded. Load the area first with getChunkAtAsync.
- A batch larger than the per-tick budget is split at chunk boundaries across several ticks. Each chunk changes atomically; the whole batch does not.
- A batch is single-use. Calling set, fill or apply after apply throws IllegalStateException.
- Block entity data is not set by a batch. Use the Bukkit API in P6 for chests and signs.

## World editors

Magnetite has no code for named plugins. Editors work through Mojang's classes with their own adapters. One gets native speed by calling BlockBatch itself, or through a community adapter in the adapters folder that does.
