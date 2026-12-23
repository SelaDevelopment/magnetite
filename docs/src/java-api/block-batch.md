# BlockBatch in the Java API

BlockBatch is how world editing plugins get native speed. You describe the edit in Java; Rust applies it in P5 Commit with no per-block Java calls.

## Why it is fast

| Path | Per block cost |
|---|---|
| Block.setType in a loop | a Java to Rust call, event checks, a lease check |
| BlockBatch | a few bytes in a native buffer, applied in bulk by Rust |

- Fills are stored as boxes, not expanded block by block.
- The changed blocks land as whole chunk sections, the way section edits of plugins with Minecraft classes land.
- A batch can span any number of chunks and tiles.
- Heightmaps, chunk packets and light update once per chunk instead of once per block.

## Lifecycle

1. MagnetiteServer.blockBatch(world) creates an empty batch. Any thread may do this.
2. Add writes with set and fill on one thread. Later writes to the same block win.
   A block outside the world height or beyond 30,000,000 throws IllegalArgumentException.
3. apply() submits it for the next P5 Commit. Any thread may do this. Batches land in the order they were submitted.
4. The future completes on the Server thread in P6 of the tick that applied the last block.

## Options

| Method | Default | Effect |
|---|---|---|
| physics(boolean) | false | true updates each changed block and its neighbors like a normal block change with physics, once the blocks of the chunk are in place |
| lighting(LightingMode) | DEFERRED | when changed blocks are relit |

| LightingMode | Behavior |
|---|---|
| IMMEDIATE | relight together with the blocks. Slowest, never stale |
| DEFERRED | up to 4,096 light changes at once, more of them chunk by chunk over the next ticks. Clients get light updates when done |
| NONE | no relight. The light stays as it was until another change near it updates it |

The mode covers the blocks of the batch. Blocks that change through neighbor updates always relight at once.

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
| changed | blocks that got another state, without follow-up changes of neighbors |
| skippedUnloaded | writes dropped because the chunk was not loaded |
| unchanged() | writes that found the same state already there or were replaced by a later write of the batch |
| applyNanos | native time to change the blocks, with the light that spread at once |

## Rules

- The writes fire no Bukkit events. BlockPlaceEvent and protection plugin checks do not see them. Check permissions before you build the batch.
- With physics the neighbor updates behave as always, so they can fire events such as BlockPhysicsEvent.
- Unloaded chunks are skipped, never loaded. Load the area first with getChunkAtAsync.
- All batches together get about 10 ms per tick. A larger batch goes on in the next tick at a chunk boundary. The blocks of one chunk change together, but the whole batch does not.
- A batch is single-use. Calling set, fill or apply after apply throws IllegalStateException.
- A batch sets no block entity data. A new chest is empty and a new sign is blank. Fill them in the callback. A replaced container drops what it holds.
- Batches submitted while the server stops still land, but their futures do not complete.
- A batch for a world that closed throws IllegalStateException in apply. When the world closes later, the rest counts as skipped.

## World editors

Magnetite has no code for named plugins. Editors work through Mojang's classes with their own adapters. One gets native speed by calling BlockBatch itself, or through a community adapter in the adapters folder that does.
