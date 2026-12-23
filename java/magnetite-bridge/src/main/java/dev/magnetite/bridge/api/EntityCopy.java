package dev.magnetite.bridge.api;

import dev.magnetite.api.snapshot.EntitySnapshot;
import dev.magnetite.api.tile.TilePos;
import dev.magnetite.bridge.Wire;
import io.papermc.paper.math.FinePosition;
import io.papermc.paper.math.Position;
import java.util.Map;
import java.util.OptionalDouble;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.IntFunction;
import org.bukkit.GameMode;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.entity.EntityType;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** What Rust copied of an entity. */
record EntityCopy(long tick, UUID uniqueId, int entityId, EntityType type, UUID worldId, FinePosition position,
        float yaw, float pitch, double motionX, double motionY, double motionZ, double life, int flags)
        implements EntitySnapshot {

    /** Chunks along one side of a tile. */
    static final int TILE_CHUNKS = 4;

    private static final int GROUND = 1;
    private static final int SNEAKING = 2;
    private static final int SPRINTING = 4;
    private static final int INVISIBLE = 8;
    private static final int PLAYER = 16;

    private static final Map<String, EntityType> TYPES = new ConcurrentHashMap<>();

    private static double number(Wire.Reader in) {
        return Double.longBitsToDouble(in.i64());
    }

    private static EntityType type(String name) {
        return TYPES.computeIfAbsent(name, key -> {
            NamespacedKey id = NamespacedKey.fromString(key);
            EntityType type = id == null ? null : Registry.ENTITY_TYPE.get(id);
            return type == null ? EntityType.UNKNOWN : type;
        });
    }

    @SuppressWarnings("deprecation")
    private static GameMode mode(int id) {
        GameMode mode = GameMode.getByValue(id);
        return mode == null ? GameMode.SURVIVAL : mode;
    }

    /** Reads one entity or player. Returns null when its world is gone. */
    static @Nullable EntitySnapshot read(long tick, IntFunction<@Nullable World> worlds, Wire.Reader in) {
        int id = in.i32();
        UUID uuid = new UUID(in.i64(), in.i64());
        EntityType type = type(in.text());
        World world = worlds.apply(in.i32());
        FinePosition position = Position.fine(number(in), number(in), number(in));
        double x = number(in);
        double y = number(in);
        double z = number(in);
        float yaw = Float.intBitsToFloat(in.i32());
        float pitch = Float.intBitsToFloat(in.i32());
        double health = number(in);
        int flags = in.i32();
        EntityCopy copy = new EntityCopy(tick, uuid, id, type, world == null ? new UUID(0, 0) : world.getUID(),
                position, yaw, pitch, x, y, z, health, flags);
        EntitySnapshot out = copy;
        if ((flags & PLAYER) != 0) {
            out = new PlayerCopy(copy, in.text(), mode(in.i32()), in.i32(), in.i32(), in.i32() != 0, in.i32(),
                    in.i32());
        }
        return world == null ? null : out;
    }

    @Override
    public Vector velocity() {
        return new Vector(motionX, motionY, motionZ);
    }

    @Override
    public TilePos tile() {
        return TilePos.ofBlock(position.blockX(), position.blockZ(), TILE_CHUNKS);
    }

    @Override
    public OptionalDouble health() {
        return Double.isNaN(life) ? OptionalDouble.empty() : OptionalDouble.of(life);
    }

    @Override
    public boolean isOnGround() {
        return (flags & GROUND) != 0;
    }

    @Override
    public boolean isSneaking() {
        return (flags & SNEAKING) != 0;
    }

    @Override
    public boolean isSprinting() {
        return (flags & SPRINTING) != 0;
    }

    @Override
    public boolean isInvisible() {
        return (flags & INVISIBLE) != 0;
    }
}
