package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.net.PacketCodec;
import io.netty.channel.ChannelHandlerContext;
import net.minecraft.network.PacketDecoder;
import net.minecraft.network.PacketListener;
import net.minecraft.network.ProtocolInfo;

/** Turns client frames into packets. Plugins look the Minecraft type up to read the protocol. */
final class FrameDecoder<T extends PacketListener> extends PacketDecoder<T> {

    private final VanillaLayer.Session session;
    final int state;

    FrameDecoder(ProtocolInfo<T> info, VanillaLayer.Session session, int state) {
        super(info);
        this.session = session;
        this.state = state;
    }

    @Override
    public void channelRead(ChannelHandlerContext ctx, Object msg) {
        PacketCodec.read(ctx, msg);
        if (session.clientState() != state) {
            session.align(ctx.pipeline());
        }
    }
}
