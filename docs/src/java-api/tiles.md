# Tiles in the Java API

Lattice splits each world into a fixed grid of tiles. Tiles are the unit of parallelism, ownership and cost.

## Geometry

| Term | Value | Notes |
|---|---|---|
| Tile | T by T chunks, T is 4 by default | TileService.tileSize() |
| Halo | M chunks around the tile, M is 2 by default | TileService.haloChunks() |
| Lease | the tile plus its halo | what the code of one tile may touch |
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
| msptAverage | mean P2 to P4 milliseconds per tick over the last 100 ticks |
| loadedChunkCount, entityCount, playerCount | what the tile owns. Players are not counted as entities |
| execute | runs a task before the tiles tick their blocks |

- Tile handles are cheap, thread-safe and equal by world and position. They read the current state with every call.
- On the Server thread the counts are live. Other threads read a copy that is at most one tick old. The first question of a tick waits for the Server thread to make it.
- Tiles are timed only while somebody asks. The first call of msptAverage or hottest starts it, so it answers 0 or an empty list. It ends 15 minutes after the last question.

## Ownership checks

- TileService.owns(location) and owns(entity) tell whether the current thread holds a lease covering it.
- During an event of a tile that is the tile and its halo. During a task of Tile.execute it is the same area around the tile of the task.
- In the serial phases, such as P6, and between ticks every location is owned. On async and network threads nothing is.
- Bukkit.isOwnedByCurrentRegion is true for everything on the Server thread, also during an event of a tile. Plugins written for region threads expect that where they may call the API.

```java
if (tiles.owns(target)) {
    target.getBlock().setType(Material.AIR);
} else {
    tiles.tileAt(target).execute(plugin, () -> target.getBlock().setType(Material.AIR));
}
```

## Tile.execute

- Callable from any thread. The task runs once, at the start of the next P3, before any tile ticks its blocks.
- It runs on the Server thread, one task after another in the order they were added. Tasks do not run in parallel, so a slow one delays the whole tick like a sync task.
- No tile ticks while it runs. Reads and writes are live, and a chunk that is not loaded loads at once. Nothing stops a task from touching other tiles, but currentLease and owns answer for its tile, so code that follows them stays correct once tasks run in parallel.
- A task does not make its tile tick. It also runs when no player is near and while the game is frozen.
- A task added by a task runs in the next tick.
- The returned future completes on the Server thread right after the task, with the exception if the task threw one. An exception that no callback waits for is logged.
- Cancelling the future before the task starts keeps it from running. The futures of waiting tasks are cancelled when the plugin is disabled.
- A disabled plugin gets an IllegalPluginAccessException.

```java
tile.execute(plugin, () -> clearDroppedItems(tile))
        .exceptionally(error -> {
            plugin.getLogger().warning("Cleanup failed: " + error);
            return null;
        });
```

## Overloaded tiles

Expensive tiles start first. When one tile is still too slow, the whole tick stretches, like vanilla lag. No tile is skipped or slowed down on its own.

hottest finds the culprits by their time over the last 100 ticks:

```java
for (Tile tile : tiles.hottest(5)) {
    sender.sendMessage(String.format("%s %d,%d  %.2f ms  %d entities",
            tile.world().getName(), tile.pos().x(), tile.pos().z(),
            tile.msptAverage(), tile.entityCount()));
}
```

For the time each tile takes, see MetricsService.tiles in [Metrics](metrics.md).
