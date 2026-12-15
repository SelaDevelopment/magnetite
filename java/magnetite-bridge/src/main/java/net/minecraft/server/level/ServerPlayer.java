// Magnetite's own server player under the Minecraft name, ahead of Mojang's jar. Not Mojang code.
package net.minecraft.server.level;

import com.mojang.authlib.GameProfile;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.RemoteChatSession;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.network.ServerGamePacketListenerImpl;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.item.component.ResolvableProfile;
import net.minecraft.world.level.GameType;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.jspecify.annotations.Nullable;

/** A server player. Plugins make their own to show players that exist only in packets. */
public class ServerPlayer extends Player {

    /** The game packet listener, which holds the connection. Set before plugins see an online player. */
    public ServerGamePacketListenerImpl connection;
    /** The game mode state. */
    public ServerPlayerGameMode gameMode;
    /** The name in the player list of a player a plugin made, or null for the plain name. */
    public @Nullable Component listName;
    private ClientInformation information;
    private int windows;

    /** Creates a player that exists only for the packets a plugin sends. */
    @SuppressWarnings("this-escape")
    public ServerPlayer(MinecraftServer server, ServerLevel level, GameProfile profile, ClientInformation information) {
        super(level, profile);
        this.gameMode = new ServerPlayerGameMode(this);
        updateOptions(information);
    }

    /** Never runs, the bridge allocates online players without a constructor. */
    protected ServerPlayer() {
        super(null, null);
        throw new IllegalStateException();
    }

    /** Returns the Bukkit player, which only online players have. */
    public CraftPlayer getBukkitEntity() {
        throw new IllegalStateException(getGameProfile().name() + " exists only in packets and has no Bukkit player");
    }

    /** Takes over the skin layers and the main hand of client settings. */
    public void updateOptions(ClientInformation settings) {
        this.information = settings;
        getEntityData().set(DATA_PLAYER_MODE_CUSTOMISATION, (byte) settings.modelCustomisation());
        getEntityData().set(DATA_PLAYER_MAIN_HAND, settings.mainHand());
    }

    /** Returns the next window id. */
    public int nextContainerCounter() {
        windows = windows % 100 + 1;
        return windows;
    }

    /** Shows the slots of a menu whose screen the client already has. */
    public void initMenu(AbstractContainerMenu menu) {
        // A player that exists only in packets has no window.
    }

    @Override
    public void closeContainer() {
        doCloseContainer();
    }

    @Override
    public void doCloseContainer() {
        containerMenu = inventoryMenu;
    }

    /** Returns the client settings. */
    public ClientInformation clientInformation() {
        return information;
    }

    @Override
    public ServerLevel level() {
        return (ServerLevel) super.level();
    }

    @Override
    public GameType gameMode() {
        return gameMode.getGameModeForPlayer();
    }

    @Override
    public ResolvableProfile getProfile() {
        return ResolvableProfile.createResolved(getGameProfile());
    }

    @Override
    public Component getDisplayName() {
        return getName();
    }

    /** Returns the name in the player list when a plugin set one. */
    public @Nullable Component getTabListDisplayName() {
        return listName;
    }

    /** Returns the order in the player list. */
    public int getTabListOrder() {
        return 0;
    }

    /** Returns the chat session. Rust keeps chat keys, so plugins get none. */
    public @Nullable RemoteChatSession getChatSession() {
        return null;
    }
}
