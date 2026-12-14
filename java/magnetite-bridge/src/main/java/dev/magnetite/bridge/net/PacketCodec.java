package dev.magnetite.bridge.net;

import io.netty.buffer.ByteBuf;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelInboundHandlerAdapter;
import io.netty.channel.ChannelOutboundHandlerAdapter;
import io.netty.channel.ChannelPromise;
import io.netty.handler.codec.EncoderException;
import io.netty.util.ReferenceCountUtil;
import java.util.ArrayList;
import java.util.List;
import org.jspecify.annotations.Nullable;

/** The decoder and encoder of a player pipeline. */
public final class PacketCodec {

    private PacketCodec() {
    }

    /** Turns a message for the client into frames. */
    static List<ByteBuf> toFrames(Object msg, PacketLayer.@Nullable Session session) {
        List<ByteBuf> out = new ArrayList<>(1);
        if (session != null ? session.clientFrames(msg, out) : msg instanceof ByteBuf frame && out.add(frame)) {
            return out;
        }
        throw new EncoderException("Cannot send " + msg.getClass().getName() + " to a client");
    }

    /** Passes a frame from the client on as what handlers see. */
    public static void read(ChannelHandlerContext ctx, Object msg) {
        PacketLayer.Session session = ctx.channel() instanceof PlayerChannel p ? p.session() : null;
        ctx.fireChannelRead(session != null && msg instanceof ByteBuf frame ? session.fromClient(frame) : msg);
    }

    /** Writes a message for the client as its frames. */
    public static void write(ChannelHandlerContext ctx, Object msg, ChannelPromise promise) {
        PacketLayer.Session session = ctx.channel() instanceof PlayerChannel p ? p.session() : null;
        List<ByteBuf> frames;
        try {
            frames = toFrames(msg, session);
        } catch (RuntimeException e) {
            ReferenceCountUtil.release(msg);
            promise.setFailure(e);
            return;
        }
        if (frames.isEmpty()) {
            promise.setSuccess();
            return;
        }
        for (int i = 0; i < frames.size() - 1; i++) {
            ctx.write(frames.get(i));
        }
        ctx.write(frames.get(frames.size() - 1), promise);
    }

    /** The vanilla decoder name, it turns client frames into packet objects. */
    public static final class Decoder extends ChannelInboundHandlerAdapter {
        @Override
        public void channelRead(ChannelHandlerContext ctx, Object msg) {
            read(ctx, msg);
        }
    }

    /** The vanilla encoder name, it turns packet objects back into frames. */
    public static final class Encoder extends ChannelOutboundHandlerAdapter {
        @Override
        public void write(ChannelHandlerContext ctx, Object msg, ChannelPromise promise) {
            PacketCodec.write(ctx, msg, promise);
        }
    }
}
