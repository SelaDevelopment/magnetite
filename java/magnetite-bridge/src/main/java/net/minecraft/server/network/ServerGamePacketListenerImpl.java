// Magnetite's own game listener under the Minecraft name. Not Mojang code.
package net.minecraft.server.network;

import com.mojang.authlib.GameProfile;
import io.papermc.paper.adventure.PaperAdventure;
import net.minecraft.network.ConnectionProtocol;
import net.minecraft.network.Connection;
import net.minecraft.network.chat.Component;
import net.minecraft.server.level.ServerPlayer;

/** The packet listener of a player in the game. */
public class ServerGamePacketListenerImpl extends ServerCommonPacketListenerImpl {

    /** The player this listener belongs to. */
    public ServerPlayer player;

    /** Creates the listener. The caller sets it on the connection. */
    public ServerGamePacketListenerImpl(Connection connection, ServerPlayer player) {
        super(connection);
        this.player = player;
    }

    /** Returns the player this connection belongs to. */
    public ServerPlayer getPlayer() {
        return player;
    }

    @Override
    public void disconnect(Component reason) {
        player.getBukkitEntity().kick(PaperAdventure.asAdventure(reason));
    }

    /** Takes the player out of the game and back to the configuration phase. */
    public void switchToConfig() {
        player.getBukkitEntity().getConnection().reenterConfiguration();
    }

    @Override
    protected GameProfile playerProfile() {
        return player.getGameProfile();
    }

    @Override
    public int latency() {
        return player.getBukkitEntity().getPing();
    }

    @Override
    public ConnectionProtocol protocol() {
        return ConnectionProtocol.PLAY;
    }

    @Override
    public boolean isAcceptingMessages() {
        return player.getBukkitEntity().isOnline();
    }
}
