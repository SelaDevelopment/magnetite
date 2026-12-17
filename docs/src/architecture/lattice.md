# Lattice, the multithreaded tick engine

Lattice is the tick engine. It runs each world on many threads without locks, region merging or ownership handoff.

## Tiles

- Each world is a fixed grid of **tiles** of T × T chunks. Default T = 4.
- A tile is **active** when it has loaded, ticking chunks. The active set is rebuilt in P0 each tick, in time proportional to the chunks that changed.
- Tiles are scheduled most expensive first on a work-stealing pool.

## Colors

Tiles are colored on a 2 × 2 checkerboard:

```text
color = (tx & 1) | ((tz & 1) << 1)

        tx=0  tx=1  tx=2  tx=3
tz=0     C0    C1    C0    C1
tz=1     C2    C3    C2    C3
tz=2     C0    C1    C0    C1
```

P2, P3 and P4 each run as four **color sub-steps**, C0 then C1, C2, C3. All active tiles of the current color run in parallel. A barrier separates sub-steps.

## Leases and the halo

- During its sub-step a tile holds a **lease**: its own chunks plus a **halo** of M = 2 chunks, 32 blocks, on every side.
- Inside the lease, the tile reads and writes chunks and entities directly.
- A write outside the lease fails with **OutOfLease** and goes to the escape queue.
- In Rust, TileLease is not Clone and lives only for one sub-step. Only the scheduler creates leases, in one audited unsafe block.
- A debug feature compare-and-swaps a per-chunk lease epoch to catch overlap bugs.

## Why same-color leases never overlap

Take two different tiles a and b of the same color.

1. Same color means Δtx and Δtz are both even. They are not both zero, so on at least one axis the tiles are at least 2 tiles apart.
2. On that axis, let b ≥ a + 2. In chunk coordinates:
   - the lease of a ends at aT + T − 1 + M
   - the lease of b starts at bT − M ≥ aT + 2T − M
3. They are disjoint when aT + T − 1 + M < aT + 2T − M, which reduces to 2M < T + 1, so **2M ≤ T**.
4. Disjoint on one axis means the rectangles are disjoint.

With T = 4 and M = 2 the leases touch but never overlap. TileGeometry in the Rust API rejects any geometry that breaks 2M ≤ T.

**Consequence.** Within a sub-step no two tiles touch the same chunk, so running them in parallel gives the same result as running them one after another. Sub-steps run in a fixed color order, so each phase equals one serial order of tiles. No locks, no merging, no handoff.

## What fits in the halo

Vanilla mechanics that reach across a tile border stay exact as long as they reach less than 32 blocks in one tick.

| Mechanic | Reach in blocks |
|---|---|
| Player reach | about 6 |
| Pistons | 13 |
| Redstone dust | 15 |
| Vanilla explosions | 16 or less |
| Rails | well under 32 per tick |

## Crossing a border

| Case | Handling |
|---|---|
| Entity moves within the lease into a neighbour tile | Re-homed immediately. A last-ticked stamp stops a second tick in the same phase. |
| Write outside the lease | OutOfLease, queued on the escape queue, replayed in P5 with a whole-world lease |
| Very long reach | TNT cannon projectiles, huge plugin explosions and long teleports go through the escape queue |
| Teleport into an unloaded chunk | Entity parks in limbo until the async load is promoted in P0 |
| Read beyond the lease | Published state behind sequence locks. Covers mob targeting at 48 blocks and plugin queries. |

## Overloaded tiles

Expensive tiles start first. If one tile still exceeds its budget, these apply in order:

1. Pure work inside the tile fans out in parallel: sensing, pathfinding, collision broad phase. Results apply serially.
2. Non-player systems in that tile are throttled.
3. **Quarantine**: a tile over budget for K ticks is ticked every other tick.
4. Otherwise the whole tick stretches, like vanilla lag.

Per-tile MSPT and quarantine state are exposed to admins, the Rust API and the Java API.

## Ownership in Rust

| Structure | Rule |
|---|---|
| World chunk map | FrozenMap. Changes only in P0, under exclusive access. |
| ChunkCell | Chunk data in an UnsafeCell, plus its published state |
| TileLease | chunk_mut returns the chunk or OutOfLease |
| Entities | Generational slab. Mutated only through a lease covering their chunk. |
| EntityPub slab | Fixed-address hot fields behind sequence locks. The owner writes without waiting; anyone reads without blocking. |
| Blocks | Paletted containers on atomic words. Owner writes are relaxed stores. Palette resizes are published through epoch reclamation. |
| Events | Firing needs the tile context mutably, so no entity borrow survives an event call. |

## Lattice and region threaded servers

| | Region threaded servers | Lattice |
|---|---|---|
| Unit | Long-lived regions that merge and split | Fixed tiles, active set rebuilt every tick |
| Time | Each region ticks on its own schedule | One global tick |
| Ownership changes | Merge, split, handoff | None. Disjointness holds by construction. |
| Crowded areas | Nearby players merge into one region on one thread | Adjacent tiles still run in four parallel color passes |
| Cross-region writes | Scheduled onto the owning region | Direct inside the halo, escape queue beyond it |
| Teleport | teleportAsync only | Sync teleport works, applied in P5 with read-your-writes |
| Legacy plugins | Refused | Run on the Server thread, with P6 as a real main window |
