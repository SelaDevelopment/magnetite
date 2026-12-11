package io.papermc.paper.network;

import io.netty.channel.Channel;

/** Called for every new connection before the handshake, so plugins add handlers like on Paper. */
@FunctionalInterface
public interface ChannelInitializeListener {

    /** Runs after the vanilla handlers were added. */
    void afterInitChannel(Channel channel);
}
