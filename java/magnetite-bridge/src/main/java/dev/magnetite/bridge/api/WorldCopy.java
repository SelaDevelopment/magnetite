package dev.magnetite.bridge.api;

import dev.magnetite.api.snapshot.ChunkSnapshotView;
import dev.magnetite.api.snapshot.EntitySnapshot;
import dev.magnetite.api.snapshot.PlayerSnapshot;
import dev.magnetite.api.snapshot.WorldSnapshot;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.world.ChunkView;
import dev.magnetite.bridge.world.MagnetiteWorld;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;
import java.util.function.IntFunction;
import org.bukkit.util.BoundingBox;

/** What Rust copied of a world at the end of one tick. */
final class WorldCopy implements WorldSnapshot {

    private static final int STORM = 1;
    private static final int THUNDER = 2;
    private static final long DAY = 24_000;

    private final long tick;
    private final UUID worldId;
    private final String worldName;
    private final long fullTime;
    private final long weather;
    private final List<EntitySnapshot> entities;
    private final List<PlayerSnapshot> players;
    private final Map<UUID, EntitySnapshot> byId = new HashMap<>();
    private final Map<Long, ChunkSnapshotView> chunks = new LinkedHashMap<>();

    /** Reads the world behind its flag. Each chunk comes from its own call. */
    WorldCopy(MagnetiteWorld world, Wire.Reader in, IntFunction<Wire.Reader> chunk) {
        this.worldId = world.getUID();
        this.worldName = world.getName();
        this.tick = in.i64();
        this.fullTime = in.i64();
        this.weather = in.i64();
        int count = in.i32();
        List<EntitySnapshot> all = new ArrayList<>();
        List<PlayerSnapshot> online = new ArrayList<>();
        for (int left = in.i32(); left > 0; left--) {
            EntitySnapshot entity = EntityCopy.read(tick, id -> world, in);
            if (entity == null) {
                continue;
            }
            all.add(entity);
            byId.put(entity.uniqueId(), entity);
            if (entity instanceof PlayerSnapshot player) {
                online.add(player);
            }
        }
        this.entities = List.copyOf(all);
        this.players = List.copyOf(online);
        for (int i = 0; i < count; i++) {
            ChunkView view = ChunkView.read(world, tick, fullTime, chunk.apply(i));
            chunks.put(key(view.getX(), view.getZ()), view);
        }
    }

    private static long key(int x, int z) {
        return (long) x << 32 | (z & 0xFFFFFFFFL);
    }

    @Override
    public long tick() {
        return tick;
    }

    @Override
    public UUID worldId() {
        return worldId;
    }

    @Override
    public String worldName() {
        return worldName;
    }

    @Override
    public long fullTime() {
        return fullTime;
    }

    @Override
    public long time() {
        return Math.floorMod(fullTime, DAY);
    }

    @Override
    public boolean hasStorm() {
        return (weather & STORM) != 0;
    }

    @Override
    public boolean isThundering() {
        return (weather & THUNDER) != 0;
    }

    @Override
    public List<EntitySnapshot> entities() {
        return entities;
    }

    @Override
    public List<PlayerSnapshot> players() {
        return players;
    }

    @Override
    public Optional<EntitySnapshot> entity(UUID uniqueId) {
        return Optional.ofNullable(byId.get(uniqueId));
    }

    @Override
    public List<EntitySnapshot> entitiesIn(BoundingBox box) {
        return entities.stream()
                .filter(e -> box.contains(e.position().x(), e.position().y(), e.position().z()))
                .toList();
    }

    @Override
    public Optional<ChunkSnapshotView> chunk(int chunkX, int chunkZ) {
        return Optional.ofNullable(chunks.get(key(chunkX, chunkZ)));
    }

    @Override
    public Collection<ChunkSnapshotView> chunks() {
        return Collections.unmodifiableCollection(chunks.values());
    }
}
