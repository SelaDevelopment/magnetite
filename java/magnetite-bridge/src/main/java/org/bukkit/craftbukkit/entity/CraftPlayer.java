package org.bukkit.craftbukkit.entity;

import com.mojang.authlib.GameProfile;
import dev.magnetite.bridge.VanillaMode;
import dev.magnetite.bridge.entity.Authlib;
import dev.magnetite.bridge.vanilla.Players;
import net.minecraft.server.level.ServerPlayer;
import org.bukkit.Bukkit;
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

    /** Returns the Minecraft server player, made on first use with a channel-less connection. */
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

    /** Returns the authlib game profile with the signed skin, or throws without authlib. */
    public GameProfile getProfile() {
        // The cast resolves the profile type only once authlib was found.
        return (GameProfile) Authlib.gameProfile(getPlayerProfile());
    }

    /** Records that the client listens on a plugin channel, firing the register event once. */
    public void addChannel(String channel) {
        String name = StandardMessenger.validateAndCorrectChannel(channel);
        if (!getListeningPluginChannels().contains(name)) {
            listenChannel(name, true);
            Bukkit.getPluginManager().callEvent(new PlayerRegisterChannelEvent(this, name));
        }
    }

    /** Records that the client stopped listening on a plugin channel. */
    public void removeChannel(String channel) {
        String name = StandardMessenger.validateAndCorrectChannel(channel);
        if (getListeningPluginChannels().contains(name)) {
            listenChannel(name, false);
            Bukkit.getPluginManager().callEvent(new PlayerUnregisterChannelEvent(this, name));
        }
    }

    /** Records a channel the client registered or unregistered, without events. */
    public abstract void listenChannel(String channel, boolean listen);
}
