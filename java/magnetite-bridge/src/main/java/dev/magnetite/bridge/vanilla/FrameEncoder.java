package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.net.PacketCodec;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelPromise;
import net.minecraft.network.PacketEncoder;
import net.minecraft.network.PacketListener;
import net.minecraft.network.ProtocolInfo;

/** Turns packets for the client into frames. Plugins look the Minecraft type up to read the protocol. */
final class FrameEncoder<T extends PacketListener> extends PacketEncoder<T> {

    private final VanillaLayer.Session session;
    final int state;

    FrameEncoder(ProtocolInfo<T> info, VanillaLayer.Session session, int state) {
        super(info);
        this.session = session;
        this.state = state;
    }

    @Override
    public void write(ChannelHandlerContext ctx, Object msg, ChannelPromise promise) {
        PacketCodec.write(ctx, msg, promise);
        if (session.serverState() != state) {
            session.align(ctx.pipeline());
        }
    }
}
