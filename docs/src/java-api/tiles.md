# Tiles in the Java API

> **Not available yet.** magnetite-api holds only the interfaces. The server does not provide them, so on Magnetite too Magnetite.find() is empty and Magnetite.server() throws IllegalStateException. This page describes the plan. Java plugins use the Paper API today.

Lattice splits each world into a fixed grid of tiles. Tiles are the unit of parallelism, ownership and cost.

## Geometry

| Term | Value | Notes |
|---|---|---|
| Tile | T by T chunks, T is 4 by default | TileService.tileSize() |
| Halo | M chunks around the tile, M is 2 by default | TileService.haloChunks() |
| Lease | the tile plus its halo | writes inside it are live |
| Color | 0 to 3 | bit 0 is the tile X parity, bit 1 the tile Z parity |

- Same-color leases never overlap, because the halo is at most half a tile. No locks, no region merging, no handoff.
- Work inside a halo is serializable. Explosions, pistons, redstone dust and rails behave exactly as in vanilla across tile borders.
- The active tile set is rebuilt every tick in P0.

TilePos does the coordinate math:

```java
int size = Magnetite.server().tiles().tileSize();

TilePos pos = TilePos.ofBlock(location.getBlockX(), location.getBlockZ(), size);
int color = pos.color();
int firstChunkX = pos.minChunkX(size);
boolean owns = pos.ownsChunk(chunkX, chunkZ, size);
long key = pos.toLong(); // handy as a map key
```

## Looking up tiles

```java
TileService tiles = Magnetite.server().tiles();

Tile here = tiles.tileAt(player.getLocation());
Tile ofEntity = tiles.tileOf(entity);

player.sendMessage("Tile " + here.pos().x() + "," + here.pos().z()
        + " color " + here.color()
        + ", " + here.playerCount() + " players"
        + ", " + here.entityCount() + " entities"
        + String.format(", %.2f ms", here.msptAverage()));
```

| Tile method | Returns |
|---|---|
| world, pos, color | identity |
| isActive | ticked in the last tick |
| isQuarantined | over budget, ticked every other tick |
| msptAverage | mean P2 to P4 time over the last 100 ticks |
| loadedChunkCount, entityCount, playerCount | counts as of the last tick |
| execute | runs a task in the tile's next P3 |

Tile handles are cheap, thread-safe and equal by world and position.

## Ownership checks

- TileService.owns(location) and owns(entity) tell whether the current thread holds a lease covering it.
- They give the same answers as Bukkit.isOwnedByCurrentRegion.
- In P6 every location is owned. On async and network threads nothing is.

```java
if (tiles.owns(target)) {
    target.getBlock().setType(Material.AIR);   // live
} else {
    tiles.tileAt(target).execute(plugin, () -> target.getBlock().setType(Material.AIR));
}
```

## Tile.execute

- Runs the task in the tile's next P3 under its lease.
- The tile counts as active for that tick, even with no players near it.
- For legacy plugins the task runs on the Server thread by lease lending. For parallel plugins it runs on the tile worker.
- The returned future completes on the thread that ran the task. It is cancelled if the plugin disables first.

```java
tile.execute(plugin, () -> clearDroppedItems(tile))
        .exceptionally(error -> {
            plugin.getLogger().warning("Cleanup failed: " + error);
            return null;
        });
```

## Overloaded tiles and quarantine

When one tile is too slow, Lattice applies these in order:

1. Fan out pure work inside the tile, such as pathfinding and collision checks.
2. Throttle non-player systems in that tile.
3. Quarantine: a tile over budget for several ticks is ticked every other tick.
4. Otherwise the whole tick stretches, like vanilla lag.

Find the culprits:

```java
for (Tile tile : tiles.hottest(5)) {
    sender.sendMessage(String.format("%s %d,%d  %.2f ms  %d entities%s",
            tile.world().getName(), tile.pos().x(), tile.pos().z(),
            tile.msptAverage(), tile.entityCount(),
            tile.isQuarantined() ? "  QUARANTINED" : ""));
}
```

For windowed history per tile, see MetricsService.tiles in [Metrics](metrics.md).
