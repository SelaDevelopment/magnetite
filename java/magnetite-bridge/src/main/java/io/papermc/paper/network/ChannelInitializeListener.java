package io.papermc.paper.network;

import io.netty.channel.Channel;

/** Called for every new connection before the handshake, so plugins can add handlers. */
@FunctionalInterface
public interface ChannelInitializeListener {

    /** Runs after the vanilla handlers were added. */
    void afterInitChannel(Channel channel);
}
