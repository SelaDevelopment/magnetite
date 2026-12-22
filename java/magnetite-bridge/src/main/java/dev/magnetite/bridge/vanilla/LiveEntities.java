package dev.magnetite.bridge.vanilla;

import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.UUID;
import java.util.function.Consumer;
import net.minecraft.util.AbortableIterationConsumer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.entity.EntityTypeTest;
import net.minecraft.world.level.entity.LevelEntityGetter;
import net.minecraft.world.phys.AABB;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.util.BoundingBox;
import org.jspecify.annotations.Nullable;

/** Finds the entities of a world as Minecraft copies. */
record LiveEntities(CraftWorld world) implements LevelEntityGetter<Entity> {

    private static List<Entity> copies(Collection<org.bukkit.entity.Entity> found) {
        List<Entity> out = new ArrayList<>(found.size());
        for (org.bukkit.entity.Entity entity : found) {
            if (entity instanceof CraftEntity made) {
                out.add(made.getHandle());
            }
        }
        return out;
    }

    private static <U extends Entity> void pick(List<Entity> all, EntityTypeTest<Entity, U> test,
            AbortableIterationConsumer<U> consumer) {
        for (Entity entity : all) {
            U cast = test.tryCast(entity);
            if (cast != null && consumer.accept(cast).shouldAbort()) {
                return;
            }
        }
    }

    private List<Entity> inside(AABB box) {
        return copies(world.getNearbyEntities(
                new BoundingBox(box.minX, box.minY, box.minZ, box.maxX, box.maxY, box.maxZ)));
    }

    @Override
    public @Nullable Entity get(int id) {
        for (org.bukkit.entity.Entity entity : world.getEntities()) {
            if (entity.getEntityId() == id && entity instanceof CraftEntity made) {
                return made.getHandle();
            }
        }
        return null;
    }

    @Override
    public @Nullable Entity get(UUID id) {
        return world.getEntity(id) instanceof CraftEntity made ? made.getHandle() : null;
    }

    @Override
    public Iterable<Entity> getAll() {
        return copies(world.getEntities());
    }

    @Override
    public <U extends Entity> void get(EntityTypeTest<Entity, U> test, AbortableIterationConsumer<U> consumer) {
        pick(copies(world.getEntities()), test, consumer);
    }

    @Override
    public void get(AABB box, Consumer<Entity> consumer) {
        inside(box).forEach(consumer);
    }

    @Override
    public <U extends Entity> void get(EntityTypeTest<Entity, U> test, AABB box,
            AbortableIterationConsumer<U> consumer) {
        pick(inside(box), test, consumer);
    }
}
