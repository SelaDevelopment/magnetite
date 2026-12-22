package ca.spottedleaf.moonrise.patches.chunk_system.level.entity;

import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.vanilla.LiveEntity;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import java.util.function.Consumer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.util.AbortableIterationConsumer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.entity.EntityTypeTest;
import net.minecraft.world.level.entity.LevelEntityGetter;
import net.minecraft.world.phys.AABB;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.event.entity.CreatureSpawnEvent.SpawnReason;
import org.jspecify.annotations.Nullable;

/** Finds the entities of a world and adds new ones. */
public final class EntityLookup implements LevelEntityGetter<Entity> {

    private final ServerLevel level;
    private final CraftWorld world;
    private final LevelEntityGetter<Entity> all;

    /** Starts with the entities of a world. */
    public EntityLookup(ServerLevel level, CraftWorld world, LevelEntityGetter<Entity> all) {
        this.level = level;
        this.world = world;
        this.all = all;
    }

    /** Returns the entities of a loaded chunk. */
    public @Nullable ChunkEntitySlices getChunk(int x, int z) {
        List<Entity> found = ServerThread.ask(() -> {
            List<Entity> out = new ArrayList<>();
            if (world.isChunkLoaded(x, z)) {
                for (org.bukkit.entity.Entity entity : world.getChunkAt(x, z).getEntities()) {
                    if (entity instanceof CraftEntity made) {
                        out.add(made.getHandle());
                    }
                }
            }
            return out;
        });
        return found.isEmpty() ? null : new ChunkEntitySlices(found);
    }

    /** Adds an entity a plugin made. */
    public boolean addNewEntity(Entity entity) {
        return addNewEntity(entity, true);
    }

    /** Adds an entity a plugin made. */
    public boolean addNewEntity(Entity entity, boolean event) {
        return LiveEntity.add(level, entity, SpawnReason.DEFAULT);
    }

    @Override
    public @Nullable Entity get(int id) {
        return all.get(id);
    }

    @Override
    public @Nullable Entity get(UUID id) {
        return all.get(id);
    }

    @Override
    public Iterable<Entity> getAll() {
        return all.getAll();
    }

    @Override
    public <U extends Entity> void get(EntityTypeTest<Entity, U> test, AbortableIterationConsumer<U> consumer) {
        all.get(test, consumer);
    }

    @Override
    public void get(AABB box, Consumer<Entity> consumer) {
        all.get(box, consumer);
    }

    @Override
    public <U extends Entity> void get(EntityTypeTest<Entity, U> test, AABB box,
            AbortableIterationConsumer<U> consumer) {
        all.get(test, box, consumer);
    }
}
