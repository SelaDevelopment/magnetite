package dev.magnetite.api.snapshot;

import dev.magnetite.api.tile.TilePos;
import io.papermc.paper.math.FinePosition;
import java.util.OptionalDouble;
import java.util.UUID;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.entity.EntityType;
import org.bukkit.util.Vector;

/** An entity's hot published fields as of one tick. Immutable. */
public interface EntitySnapshot {

    /** Returns the tick these values were published in. */
    long tick();

    /** Returns the entity UUID. */
    UUID uniqueId();

    /** Returns the network entity id, the same id Bukkit reports. */
    int entityId();

    /** Returns the vanilla entity type, never null. */
    EntityType type();

    /** Returns the UUID of the world the entity was in. */
    UUID worldId();

    /** Returns the position in blocks at sub block precision. */
    FinePosition position();

    /** Returns the yaw in degrees, where 0 faces south. */
    float yaw();

    /** Returns the pitch in degrees, negative looking up. */
    float pitch();

    /** Returns the velocity as a new vector in blocks per tick. */
    Vector velocity();

    /** Returns the tile that owned the entity. */
    TilePos tile();

    /** Returns the health of a living entity, empty for non living ones. */
    OptionalDouble health();

    /** Tells whether the entity was on the ground. */
    boolean isOnGround();

    /** Tells whether the entity was sneaking. */
    boolean isSneaking();

    /** Tells whether the entity was sprinting. */
    boolean isSprinting();

    /** Tells whether the entity was invisible. */
    boolean isInvisible();

    /** Builds a new mutable location from this snapshot in the given world. */
    default Location toLocation(World world) {
        FinePosition p = position();
        return new Location(world, p.x(), p.y(), p.z(), yaw(), pitch());
    }
}
