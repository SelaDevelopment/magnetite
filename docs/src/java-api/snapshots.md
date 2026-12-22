# Snapshots in the Java API

> **Not available yet.** magnetite-api holds only the interfaces. The server does not provide them, so on Magnetite too Magnetite.find() is empty and Magnetite.server() throws IllegalStateException. This page describes the plan. Java plugins use the Paper API today.

Snapshots are immutable copies of published state. They are safe on any thread, never block the tick, and say which tick they reflect.

## Two kinds of read

| Read | Call | Consistency | Cost |
|---|---|---|---|
| Single object | entity, player, players | atomic per object | cheap, immediate |
| World capture | request(world).submit(), capture(world) | the whole capture is one tick | copied in the next P7, async |

## Tick numbers

- Every snapshot has tick(), the tick it reflects.
- SnapshotService.publishedTick() is the last tick whose P7 Publish finished.
- Compare ticks to detect staleness or to order results from different calls.

## Seqlock semantics

Hot published fields such as position, rotation, velocity, health and flags live in a fixed-address slab. Each record has a sequence counter.

- The owning tile writes without waiting. It makes the counter odd, writes the fields, then makes it even again.
- A reader copies the record and checks that the counter was even and did not change. If it changed, the reader retries.
- So a single EntitySnapshot never mixes two writes, and neither side ever blocks.
- Different single-object reads may come from different ticks. players() can differ by one tick between elements.

## Consistent world captures

- request(world) builds a SnapshotRequest. submit() queues it for the next P7 Publish.
- P7 is read-only, so nothing changes while Magnetite copies. Every entity, player and chunk in one WorldSnapshot reflects the same tick.
- The copy cost is charged to that P7. Request only the chunks you need.
- Unloaded chunks are skipped, never loaded. Load them first with getChunkAtAsync if needed.
- The future completes on the async pool, never on a tick thread, so heavy callbacks are fine.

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
- Adds tick(), worldId(), minHeight() and maxHeight().

## Snapshots or live Bukkit calls

| Need | Use |
|---|---|
| Change the world | Bukkit API in your lease, a scheduler, or BlockBatch |
| Read near your own code, in your lease | Bukkit API, it is live |
| Read from async, network or another tile | snapshots, or Bukkit getters that read published state |
| Many objects that must agree | a world capture |
