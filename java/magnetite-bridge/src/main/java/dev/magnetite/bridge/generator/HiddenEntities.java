package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.entity.Unspawned;
import java.util.Map;
import org.bukkit.World;
import org.bukkit.entity.Entity;
import org.jspecify.annotations.Nullable;

/** Makes entities that no world ever gets. Server thread only. */
interface HiddenEntities {

    /** The entities of the running server. */
    HiddenEntities SERVER = new HiddenEntities() {
        @Override
        public @Nullable Entity make(World world, Map<String, Object> saved) {
            return Unspawned.make(world, saved);
        }

        @Override
        public boolean waits(Entity entity) {
            return Unspawned.waits(entity);
        }

        @Override
        public @Nullable Map<String, Object> save(Entity entity) {
            return Unspawned.save(entity);
        }

        @Override
        public void drop(Entity entity) {
            Unspawned.drop(entity);
        }
    };

    /** Makes an entity from saved data with its id. */
    @Nullable Entity make(World world, Map<String, Object> saved);

    /** Tells whether no world has an entity yet. */
    boolean waits(Entity entity);

    /** Returns the saved data of an entity with its id unless it is gone. */
    @Nullable Map<String, Object> save(Entity entity);

    /** Throws an entity away. */
    void drop(Entity entity);
}
