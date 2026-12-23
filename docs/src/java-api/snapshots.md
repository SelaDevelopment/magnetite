# Snapshots in the Java API

Snapshots are immutable copies of published state. They are safe on any thread, never block the tick, and say which tick they reflect.

## Two kinds of read

| Read | Call | Consistency | Cost |
|---|---|---|---|
| Single object | entity, player, players | the last published tick | cheap, immediate |
| World capture | request(world).submit(), capture(world) | the whole capture is one tick | copied in the next P7, async |

## Tick numbers

- Every snapshot has tick(), the tick it reflects.
- SnapshotService.publishedTick() is the last tick whose P7 Publish finished.
- Compare ticks to detect staleness or to order results from different calls.

## How single reads work

At the end of each tick, in P7 Publish, Magnetite copies the fields of every entity: position, rotation, velocity, health, flags and the player fields. Readers of any thread share that copy.

- Every value of one answer comes from the same tick. Two calls can see two different ticks.
- A change a plugin makes shows in the snapshots after the P7 of that tick.
- The copies are made only while somebody reads them. They start with the first call and stop after 1,200 ticks without one.
- So the first call finds no copy. It reads the live server and carries the tick in progress. On another thread than the Server thread it waits until the server is between two pieces of work, usually less than one tick.
- When the server is busy for more than 15 seconds that first call throws IllegalStateException.

## Consistent world captures

- request(world) builds a SnapshotRequest. submit() queues it for the next P7 Publish.
- P7 is read-only, so nothing changes while Magnetite copies. Every entity, player and chunk in one WorldSnapshot reflects the same tick.
- The copy cost is charged to that P7. Request only the chunks you need.
- Blocks, biomes, light and the heightmap come along with each chunk. Block entities such as chests and signs do not.
- The light is what the chunk had then. After a very large edit it can still be on its way.
- Unloaded chunks are skipped, never loaded. Load them first with getChunkAtAsync if needed.
- The future completes on the async pool, never on a tick thread, so heavy callbacks are fine.
- When the world closes before the capture, the future completes with an IllegalStateException.
- A capture that still waits when the server stops never completes.
- A request is single-use. Calling its methods after submit throws IllegalStateException.

## Examples

Single entity, any thread:

```java
SnapshotService snapshots = Magnetite.server().snapshots();

snapshots.entity(entity).ifPresent(snap -> {
    FinePosition p = snap.position();
    double health = snap.health().orElse(0);
    log.info(snap.type() + " at " + p.x() + " " + p.y() + " " + p.z()
            + ", health " + health + ", tick " + snap.tick());
});
```

All online players, for a web dashboard:

```java
for (PlayerSnapshot p : snapshots.players()) {
    dashboard.update(p.uniqueId(), p.name(), p.gameMode(), p.ping(), p.position());
}
```

Consistent region capture for a map renderer:

```java
snapshots.request(world)
        .entities(false)
        .chunks(-16, -16, 15, 15)
        .submit()
        .thenAccept(snap -> {
            for (ChunkSnapshotView chunk : snap.chunks()) {
                for (int x = 0; x < 16; x++) {
                    for (int z = 0; z < 16; z++) {
                        int y = chunk.getHighestBlockYAt(x, z);
                        renderer.plot(chunk.getX() * 16 + x, chunk.getZ() * 16 + z,
                                chunk.getBlockType(x, y, z));
                    }
                }
            }
            renderer.finish(snap.tick());
        });
```

Entities in an area, all from one tick:

```java
snapshots.capture(world).thenAccept(snap -> {
    BoundingBox arena = new BoundingBox(-50, 0, -50, 50, 128, 50);
    long zombies = snap.entitiesIn(arena).stream()
            .filter(e -> e.type() == EntityType.ZOMBIE)
            .count();
    log.info(zombies + " zombies in the arena at tick " + snap.tick());
});
```

## ChunkSnapshotView

- Extends Bukkit's ChunkSnapshot, so existing code that takes a ChunkSnapshot accepts it.
- Always has the heightmap and the biomes.
- Keeps the blocks packed the way the server does, so many chunks fit in memory.
- Adds tick(), worldId(), minHeight() and maxHeight().

## Snapshots or live Bukkit calls

| Need | Use |
|---|---|
| Change the world | Bukkit API in your lease, a scheduler, or BlockBatch |
| Read near your own code, in your lease | Bukkit API, it is live |
| Read from async, network or another tile | snapshots, or Bukkit getters that read published state |
| Many objects that must agree | a world capture |
