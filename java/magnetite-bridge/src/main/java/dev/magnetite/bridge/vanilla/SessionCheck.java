package dev.magnetite.bridge.vanilla;

import com.mojang.authlib.GameProfile;
import com.mojang.authlib.exceptions.AuthenticationUnavailableException;
import com.mojang.authlib.minecraft.SessionService;
import com.mojang.authlib.services.MinecraftServicesDiscoveryService;
import com.mojang.authlib.services.ProfileResult;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.AuthlibProfiles;
import dev.magnetite.bridge.entity.PlayerProfiles;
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
import org.bukkit.craftbukkit.CraftServer;
import org.jspecify.annotations.Nullable;

/** Asks for the account of a client that a plugin exchanged keys with. */
public final class SessionCheck {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static final int KNOWN = 1;
    private static final int REFUSED = 2;
    private static final int UNREACHABLE = 3;
    private static @Nullable SessionService service;

    private SessionCheck() {
    }

    /** Returns what answers the checks. */
    public static synchronized SessionService service() {
        SessionService known = service == null ? placed() : service;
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

    // Returns the service a plugin put in the place of the one of the server.
    private static @Nullable SessionService placed() {
        if (!(Bukkit.getServer() instanceof CraftServer craft)) {
            return null;
        }
        SessionService now = craft.getServer().services().sessionService();
        return LiveServices.isOwn(now) ? null : now;
    }

    /** Checks an account with the service of a plugin. Empty when no plugin put one in place. */
    static byte[] ask(String name, String digest, @Nullable InetAddress address) {
        SessionService other = placed();
        return other == null ? new byte[0] : ask(other, name, digest, address);
    }

    /** Asks a session service and packs its answer. */
    static byte[] ask(SessionService other, String name, String digest, @Nullable InetAddress address) {
        try {
            ProfileResult result = other.hasJoinedServer(name, digest, address);
            if (result == null) {
                return new Wire.Writer().i32(REFUSED).toBytes();
            }
            GameProfile profile = result.profile();
            Wire.Writer w = new Wire.Writer().i32(KNOWN).text(profile.name())
                    .i64(profile.id().getMostSignificantBits()).i64(profile.id().getLeastSignificantBits());
            return PlayerProfiles.writeProperties(w, AuthlibProfiles.properties(profile)).toBytes();
        } catch (AuthenticationUnavailableException | RuntimeException e) {
            LOGGER.log(Level.WARNING, "Could not check the account of " + name, e);
            return new Wire.Writer().i32(UNREACHABLE).toBytes();
        }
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
