package dev.magnetite.bridge.net;

import com.destroystokyo.paper.profile.PlayerProfile;
import io.netty.buffer.ByteBuf;
import io.netty.channel.Channel;
import io.netty.channel.ChannelHandler;
import io.netty.channel.ChannelPipeline;
import java.net.InetAddress;
import java.util.List;
import net.minecraft.server.network.ServerCommonPacketListenerImpl;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.jspecify.annotations.Nullable;

/** Turns frames into Minecraft packet objects and back. */
public interface PacketLayer {

    /** Creates the packet_handler of a new pipeline. */
    ConnectionHandler packetHandler(Channel channel);

    /** Creates the codec state of one channel. */
    Session session(boolean play);

    /** Gives the server player of a joining player its connection. */
    void bind(CraftPlayer player, ConnectionHandler handler);

    /** Makes the listener of a player who has not joined. */
    ServerCommonPacketListenerImpl pending(ConnectionHandler handler, PlayerProfile profile);

    /** Checks an account with the session service of a plugin. Empty when no plugin put one in place. */
    byte[] account(String name, String digest, @Nullable InetAddress address);

    /** Returns the listener of a player in the game. */
    @Nullable ServerCommonPacketListenerImpl playing(CraftPlayer player);

    /** The protocol state of one channel. */
    interface Session {

        /** Turns a frame from the client into what handlers see. */
        Object fromClient(ByteBuf frame);

        /** Turns frames for the client into what handlers see. */
        Batch forClient(Frames frames, boolean objects);

        /** Adds the frames of a message for the client. */
        boolean clientFrames(Object msg, List<ByteBuf> out);

        /** Returns the frame of a message for the server. */
        @Nullable ByteBuf serverFrame(Object msg);

        /** Marks that both directions are in the play phase. */
        void enterPlay();

        /** Tells whether packets for the client are in the play phase. */
        boolean inPlay();

        /** Creates the decoder of the current state. */
        ChannelHandler decoder();

        /** Creates the encoder of the current state. */
        ChannelHandler encoder();

        /** Replaces the decoder and encoder that belong to an earlier state. */
        void align(ChannelPipeline pipeline);
    }
}
