package org.bukkit.craftbukkit;

import dev.magnetite.bridge.base.AbstractChunk;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.status.ChunkStatus;

/** A chunk under its CraftBukkit name. */
public abstract class CraftChunk extends AbstractChunk {

    /** Returns the Minecraft chunk. */
    public ChunkAccess getHandle(ChunkStatus status) {
        return ((CraftWorld) getWorld()).getHandle().getChunk(getX(), getZ(), status, true);
    }
}
