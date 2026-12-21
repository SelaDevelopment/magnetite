package io.papermc.paper.connection;

import net.minecraft.server.network.ServerCommonPacketListenerImpl;
import org.jspecify.annotations.NullMarked;
import org.jspecify.annotations.Nullable;

/** The base of the connections plugins get. */
@NullMarked
public abstract class PaperCommonConnection<T extends ServerCommonPacketListenerImpl> {

    /** The packet listener. Plugins read it through reflection. */
    protected final @Nullable T packetListener;

    /** Makes a connection with the listener of its player. */
    protected PaperCommonConnection(@Nullable T packetListener) {
        this.packetListener = packetListener;
    }
}
