package dev.magnetite.bridge.api;

import dev.magnetite.api.snapshot.PlayerSnapshot;
import dev.magnetite.api.tile.TilePos;
import io.papermc.paper.math.FinePosition;
import java.util.OptionalDouble;
import java.util.UUID;
import org.bukkit.GameMode;
import org.bukkit.entity.EntityType;
import org.bukkit.util.Vector;

/** What Rust copied of a player. */
record PlayerCopy(EntityCopy entity, String name, GameMode gameMode, int ping, int foodLevel, boolean isFlying,
        int heldItemSlot, int viewDistance) implements PlayerSnapshot {

    @Override
    public long tick() {
        return entity.tick();
    }

    @Override
    public UUID uniqueId() {
        return entity.uniqueId();
    }

    @Override
    public int entityId() {
        return entity.entityId();
    }

    @Override
    public EntityType type() {
        return entity.type();
    }

    @Override
    public UUID worldId() {
        return entity.worldId();
    }

    @Override
    public FinePosition position() {
        return entity.position();
    }

    @Override
    public float yaw() {
        return entity.yaw();
    }

    @Override
    public float pitch() {
        return entity.pitch();
    }

    @Override
    public Vector velocity() {
        return entity.velocity();
    }

    @Override
    public TilePos tile() {
        return entity.tile();
    }

    @Override
    public OptionalDouble health() {
        return entity.health();
    }

    @Override
    public boolean isOnGround() {
        return entity.isOnGround();
    }

    @Override
    public boolean isSneaking() {
        return entity.isSneaking();
    }

    @Override
    public boolean isSprinting() {
        return entity.isSprinting();
    }

    @Override
    public boolean isInvisible() {
        return entity.isInvisible();
    }
}
