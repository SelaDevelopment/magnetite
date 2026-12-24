package dev.magnetite.bridge.vanilla;

import com.mojang.authlib.GameProfile;
import com.mojang.authlib.exceptions.AuthenticationUnavailableException;
import com.mojang.authlib.minecraft.SessionService;
import com.mojang.authlib.services.MinecraftServicesDiscoveryService;
import com.mojang.authlib.services.ProfileResult;
import dev.magnetite.bridge.server.MagnetiteServer;
import dev.magnetite.bridge.server.MinecraftVersion;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.Proxy;
import java.net.SocketAddress;
import java.util.function.Consumer;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.minecraft.network.chat.Component;
import org.bukkit.Bukkit;
import org.jspecify.annotations.Nullable;

/** Asks for the account of a client that a plugin exchanged keys with. */
public final class SessionCheck {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static @Nullable SessionService service;

    private SessionCheck() {
    }

    /** Returns what answers the checks. */
    public static synchronized SessionService service() {
        SessionService known = service;
        if (known == null) {
            known = MinecraftServicesDiscoveryService.create(Proxy.NO_PROXY, false, MinecraftVersion.NAME)
                    .createMinecraftSessionService();
            service = known;
        }
        return known;
    }

    /** Sets what answers the checks. */
    static synchronized void use(@Nullable SessionService other) {
        service = other;
    }

    /** Checks a client on a thread of its own and hands over its profile or the reason to refuse it. */
    public static void start(String name, String digest, @Nullable SocketAddress address,
            Consumer<GameProfile> joined, Consumer<Component> refused) {
        Thread.ofVirtual().name("Session check").start(() -> {
            GameProfile profile = null;
            String reason = "multiplayer.disconnect.unverified_username";
            try {
                ProfileResult result = service().hasJoinedServer(name, digest, origin(address));
                profile = result == null ? null : result.profile();
            } catch (AuthenticationUnavailableException | RuntimeException e) {
                LOGGER.log(Level.WARNING, "Could not check the account of " + name, e);
                reason = "multiplayer.disconnect.authservers_down";
            }
            if (profile != null) {
                joined.accept(profile);
            } else {
                refused.accept(Component.translatable(reason));
            }
        });
    }

    // The address counts when the server refuses clients behind another one.
    private static @Nullable InetAddress origin(@Nullable SocketAddress address) {
        return address instanceof InetSocketAddress known && Bukkit.getServer() instanceof MagnetiteServer server
                && server.config().bool("prevent-proxy-connections", false) ? known.getAddress() : null;
    }
}
