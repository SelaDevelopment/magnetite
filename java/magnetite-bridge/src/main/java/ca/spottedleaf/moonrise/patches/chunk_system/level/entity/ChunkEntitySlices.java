package ca.spottedleaf.moonrise.patches.chunk_system.level.entity;

import java.util.List;
import net.minecraft.world.entity.Entity;

/** The entities of one chunk. */
public final class ChunkEntitySlices {

    private final List<Entity> entities;

    ChunkEntitySlices(List<Entity> entities) {
        this.entities = entities;
    }

    /** Returns every entity. */
    public List<Entity> getAllEntities() {
        return entities;
    }
}
