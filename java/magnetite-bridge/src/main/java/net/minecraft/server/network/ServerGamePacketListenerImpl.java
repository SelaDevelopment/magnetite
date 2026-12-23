// Magnetite's own game listener under the Minecraft name. Not Mojang code.
package net.minecraft.server.network;

import com.mojang.authlib.GameProfile;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.vanilla.PlayerActs;
import io.papermc.paper.adventure.PaperAdventure;
import java.net.SocketAddress;
import java.util.Set;
import net.minecraft.network.Connection;
import net.minecraft.network.ConnectionProtocol;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.PlayerChatMessage;
import net.minecraft.network.protocol.game.ClientboundBlockChangedAckPacket;
import net.minecraft.network.protocol.game.GameProtocols;
import net.minecraft.network.protocol.game.ServerboundContainerClosePacket;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.util.StringUtil;
import net.minecraft.world.entity.PositionMoveRotation;
import net.minecraft.world.entity.Relative;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Location;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.event.player.PlayerKickEvent;
import org.bukkit.event.player.PlayerTeleportEvent;
import org.jspecify.annotations.Nullable;

/** The packet listener of a player in the game. */
public class ServerGamePacketListenerImpl extends ServerCommonPacketListenerImpl
        implements ServerPlayerConnection, GameProtocols.Context {

    /** The player this listener belongs to. */
    public ServerPlayer player;

    /** Creates the listener. The caller sets it on the connection. */
    public ServerGamePacketListenerImpl(Connection connection, ServerPlayer player) {
        super(connection);
        this.player = player;
    }

    @Override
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

    @Override
    public boolean hasInfiniteMaterials() {
        return player.hasInfiniteMaterials();
    }

    @Override
    public boolean canUseCommandBlocks() {
        return player.canUseGameMasterBlocks();
    }

    /** Sends a chat message of the player. */
    public void chat(String text, PlayerChatMessage message, boolean async) {
        player.getBukkitEntity().chat(text);
    }

    // Plugins call this by reflection to run a command of the player.
    private void handleCommand(String command) {
        player.getBukkitEntity().chat(command.startsWith("/") ? command : "/" + command);
    }

    // Plugins call this by reflection.
    private static boolean isChatMessageIllegal(String text) {
        return !text.chars().allMatch(StringUtil::isAllowedChatCharacter);
    }

    // Plugins call this by reflection.
    private void detectChatRateSpam() {
        // Rust counts chat messages.
    }

    // Plugins call this by reflection.
    private void detectCommandRateSpam() {
        // Rust counts commands.
    }

    /** Returns the Bukkit player. */
    public CraftPlayer getCraftPlayer() {
        return player.getBukkitEntity();
    }

    /** Tells whether the player left. */
    public boolean isDisconnected() {
        return !player.getBukkitEntity().isOnline();
    }

    /** Returns the client address. */
    public @Nullable SocketAddress getRemoteAddress() {
        return connection.getRemoteAddress();
    }

    /** Returns the client address. */
    public @Nullable SocketAddress getRawAddress() {
        return connection.getRemoteAddress();
    }

    /** Disconnects the player. */
    public void disconnect(net.kyori.adventure.text.Component reason) {
        player.getBukkitEntity().kick(reason);
    }

    /** Disconnects the player for a cause. */
    public void disconnect(net.kyori.adventure.text.Component reason, PlayerKickEvent.Cause cause) {
        player.getBukkitEntity().kick(reason, cause);
    }

    /** Disconnects the player for a cause. */
    public void disconnect(Component reason, PlayerKickEvent.Cause cause) {
        disconnect(PaperAdventure.asAdventure(reason), cause);
    }

    /** Disconnects the player from any thread. */
    public void disconnectAsync(net.kyori.adventure.text.Component reason, PlayerKickEvent.Cause cause) {
        ServerThread.callback(() -> disconnect(reason, cause));
    }

    /** Disconnects the player from any thread. */
    public void disconnectAsync(Component reason, PlayerKickEvent.Cause cause) {
        disconnectAsync(PaperAdventure.asAdventure(reason), cause);
    }

    /** Moves the player. */
    public void teleport(double x, double y, double z, float yaw, float pitch) {
        teleport(x, y, z, yaw, pitch, PlayerTeleportEvent.TeleportCause.UNKNOWN);
    }

    /** Moves the player for a cause. */
    public boolean teleport(double x, double y, double z, float yaw, float pitch,
            PlayerTeleportEvent.TeleportCause cause) {
        return teleport(new PositionMoveRotation(new Vec3(x, y, z), Vec3.ZERO, yaw, pitch), Set.of(), cause);
    }

    /** Moves the player to a place that may be relative. */
    public void teleport(PositionMoveRotation to, Set<Relative> relatives) {
        teleport(to, relatives, PlayerTeleportEvent.TeleportCause.UNKNOWN);
    }

    /** Moves the player to a place that may be relative for a cause. */
    public boolean teleport(PositionMoveRotation to, Set<Relative> relatives,
            PlayerTeleportEvent.TeleportCause cause) {
        return PlayerActs.teleport(player, player.level(), to, relatives, cause);
    }

    /** Moves the player without an event. */
    public void internalTeleport(Location to) {
        ((MagnetitePlayer) player.getBukkitEntity()).teleportDirect(to);
    }

    /** Moves the player without an event. */
    public void internalTeleport(double x, double y, double z, float yaw, float pitch) {
        internalTeleport(new Location(player.getBukkitEntity().getWorld(), x, y, z, yaw, pitch));
    }

    /** Moves the player to a place that may be relative without an event. */
    public void internalTeleport(PositionMoveRotation to, Set<Relative> relatives) {
        PositionMoveRotation at = PositionMoveRotation.calculateAbsolute(new PositionMoveRotation(player.position(),
                player.getDeltaMovement(), player.getYRot(), player.getXRot()), to, relatives);
        Vec3 place = at.position();
        internalTeleport(place.x, place.y, place.z, at.yRot(), at.xRot());
    }

    /** Starts the movement checks again from where the player is. */
    public void resetPosition() {
        // Rust starts them again with every teleport.
    }

    /** Tells the client that its block changes were handled. */
    public void ackBlockChangesUpTo(int sequence) {
        ServerThread.later(() -> send(new ClientboundBlockChangedAckPacket(sequence)));
    }

    /** Closes the menu of a client that closed its screen. */
    public void handleContainerClose(ServerboundContainerClosePacket packet) {
        player.doCloseContainer();
    }
}
