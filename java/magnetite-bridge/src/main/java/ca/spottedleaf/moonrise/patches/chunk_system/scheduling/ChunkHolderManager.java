package ca.spottedleaf.moonrise.patches.chunk_system.scheduling;

import net.minecraft.server.level.TicketType;

/** The tickets plugins name. */
public final class ChunkHolderManager {

    /** Keeps a chunk for a moment. */
    public static final TicketType UNLOAD_COOLDOWN = TicketType.UNKNOWN;

    private ChunkHolderManager() {
    }
}
