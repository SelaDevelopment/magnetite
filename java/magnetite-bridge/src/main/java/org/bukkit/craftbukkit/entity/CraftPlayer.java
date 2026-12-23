package org.bukkit.craftbukkit.entity;

import com.mojang.authlib.GameProfile;
import dev.magnetite.bridge.VanillaMode;
import dev.magnetite.bridge.entity.Authlib;
import dev.magnetite.bridge.vanilla.Players;
import java.util.Set;
import net.minecraft.server.level.ServerPlayer;
import org.bukkit.Bukkit;
import org.bukkit.craftbukkit.persistence.CraftPersistentDataContainer;
import org.bukkit.event.player.PlayerRegisterChannelEvent;
import org.bukkit.event.player.PlayerUnregisterChannelEvent;
import org.bukkit.plugin.messaging.StandardMessenger;
import org.jspecify.annotations.Nullable;

/** CraftBukkit shaped player class. */
public abstract class CraftPlayer extends CraftHumanEntity {

    private final Object handleLock = new Object();
    private volatile @Nullable ServerPlayer handle;

    /** Creates the player. */
    protected CraftPlayer() {
    }

    /** Returns the Minecraft server player. */
    public ServerPlayer getHandle() {
        if (!VanillaMode.ready()) {
            throw new UnsupportedOperationException(VanillaMode.ABSENT);
        }
        ServerPlayer known = handle;
        if (known != null) {
            Players.catchUp(known);
            return known;
        }
        synchronized (handleLock) {
            known = handle;
            if (known == null) {
                known = Players.create(this);
                handle = known;
            }
            return known;
        }
    }

    @Override
    protected final void profileChanged() {
        ServerPlayer known = handle;
        if (known != null) {
            Players.showProfile(known);
        }
    }

    /** Tells plugins that kept the server player that it left. */
    protected final void removeHandle() {
        ServerPlayer known = handle;
        if (known != null) {
            Players.remove(known);
        }
    }

    /** Returns the authlib game profile with the signed skin. */
    public GameProfile getProfile() {
        // The cast resolves the profile type only once authlib was found.
        return (GameProfile) Authlib.gameProfile(getPlayerProfile());
    }

    // Channels a client may listen on.
    private static final int MOST_CHANNELS = Boolean.getBoolean("paper.disableChannelLimit") ? Integer.MAX_VALUE
            : Integer.getInteger("paper.pluginMessageChannelLimit", 128);

    /** Records that the client listens on a plugin channel. Returns whether that is new. */
    public boolean addChannel(String channel) {
        Set<String> known = getListeningPluginChannels();
        if (known.size() >= MOST_CHANNELS) {
            throw new IllegalStateException("Cannot register channel. Too many channels registered!");
        }
        String name = StandardMessenger.validateAndCorrectChannel(channel);
        if (known.contains(name)) {
            return false;
        }
        listenChannel(name, true);
        Bukkit.getPluginManager().callEvent(new PlayerRegisterChannelEvent(this, name));
        return true;
    }

    /** Records that the client stopped listening on a plugin channel. Returns whether it did listen. */
    public boolean removeChannel(String channel) {
        String name = StandardMessenger.validateAndCorrectChannel(channel);
        if (!getListeningPluginChannels().contains(name)) {
            return false;
        }
        listenChannel(name, false);
        Bukkit.getPluginManager().callEvent(new PlayerUnregisterChannelEvent(this, name));
        return true;
    }

    /** Records a channel the client registered or unregistered. */
    public abstract void listenChannel(String channel, boolean listen);

    @Override
    public abstract CraftPersistentDataContainer getPersistentDataContainer();
}
