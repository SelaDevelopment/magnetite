package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.player.PlayerConnectionCloseEvent;
import com.destroystokyo.paper.event.player.PlayerHandshakeEvent;
import com.destroystokyo.paper.event.profile.ProfileWhitelistVerifyEvent;
import com.destroystokyo.paper.profile.PlayerProfile;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.ConfiguringConnection;
import dev.magnetite.bridge.entity.LoginConnection;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.entity.MagnetitePlayerProfile;
import dev.magnetite.bridge.entity.PlayerProfiles;
import dev.magnetite.bridge.world.MagnetiteWorld;
import io.papermc.paper.connection.PlayerConnection;
import io.papermc.paper.event.connection.PlayerConnectionValidateLoginEvent;
import io.papermc.paper.event.connection.configuration.PlayerCodeOfConductSendEvent;
import io.papermc.paper.event.connection.configuration.PlayerConnectionInitialConfigureEvent;
import io.papermc.paper.event.connection.configuration.PlayerConnectionReconfigureEvent;
import io.papermc.paper.event.player.AsyncPlayerSpawnLocationEvent;
import io.papermc.paper.event.player.PlayerServerFullCheckEvent;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.util.Objects;
import java.util.Set;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import org.bukkit.Location;
import org.bukkit.entity.Player;
import org.bukkit.event.player.AsyncPlayerPreLoginEvent;
import org.bukkit.event.player.PlayerKickEvent;
import org.bukkit.event.player.PlayerLinksSendEvent;
import org.bukkit.event.player.PlayerLoginEvent;
import org.bukkit.event.player.PlayerPreLoginEvent;
import org.jspecify.annotations.Nullable;
import org.spigotmc.event.player.PlayerSpawnLocationEvent;

/** Hook events of connections from the handshake to the end. */
final class LoginHooks {

    static final int HANDSHAKE = 310;
    static final int PRE_LOGIN = 311;
    static final int SYNC_PRE_LOGIN = 312;
    static final int CHECK_LOGIN = 313;
    static final int BEGIN_CONFIGURE = 314;
    static final int LINKS = 315;
    static final int CONDUCT = 316;
    static final int ENTRY_PLACE = 317;
    static final int JOIN_PLACE = 318;
    static final int CONNECTION_CLOSE = 319;
    static final int KICK = 320;
    static final int RECONFIGURE = 345;

    // Events that run on network threads.
    static final Set<Integer> NETWORK = Set.of(HANDSHAKE, PRE_LOGIN, BEGIN_CONFIGURE, ENTRY_PLACE);

    private LoginHooks() {
    }

    @SuppressWarnings({"deprecation", "removal"})
    static void add() {
        Hooks.on(HANDSHAKE, "HANDSHAKE", LoginHooks::handshake, PlayerHandshakeEvent::getHandlerList);
        Hooks.on(PRE_LOGIN, "PRE_LOGIN", LoginHooks::preLogin, AsyncPlayerPreLoginEvent::getHandlerList);
        Hooks.on(SYNC_PRE_LOGIN, "SYNC_PRE_LOGIN", LoginHooks::syncPreLogin, PlayerPreLoginEvent::getHandlerList);
        Hooks.on(CHECK_LOGIN, "CHECK_LOGIN", LoginHooks::check, ProfileWhitelistVerifyEvent::getHandlerList,
                PlayerServerFullCheckEvent::getHandlerList, PlayerConnectionValidateLoginEvent::getHandlerList);
        Hooks.on(BEGIN_CONFIGURE, "BEGIN_CONFIGURE", LoginHooks::beginConfigure,
                PlayerConnectionInitialConfigureEvent::getHandlerList);
        Hooks.on(LINKS, "LINKS", LoginHooks::links, PlayerLinksSendEvent::getHandlerList);
        Hooks.on(CONDUCT, "CONDUCT", LoginHooks::conduct, PlayerCodeOfConductSendEvent::getHandlerList);
        Hooks.on(ENTRY_PLACE, "ENTRY_PLACE", LoginHooks::entryPlace, AsyncPlayerSpawnLocationEvent::getHandlerList);
        Hooks.on(JOIN_PLACE, "JOIN_PLACE", LoginHooks::joinPlace, PlayerSpawnLocationEvent::getHandlerList);
        Hooks.on(CONNECTION_CLOSE, "CONNECTION_CLOSE", LoginHooks::closed, PlayerConnectionCloseEvent::getHandlerList);
        Hooks.on(KICK, "KICK", LoginHooks::kick, PlayerKickEvent::getHandlerList);
    }

    // Handshake host, socket address and whether a proxy is trusted. Result failure or the new details.
    private static byte[] handshake(EventIn in) {
        PlayerHandshakeEvent event = new PlayerHandshakeEvent(in.text(), in.text(), !in.flag());
        Hooks.call(in, event);
        Wire.Writer w = EventIn.result(event.isCancelled());
        if (event.isFailed()) {
            return w.i32(1).text(Text.toJson(event.failMessage())).toBytes();
        }
        UUID id = event.getUniqueId();
        w.i32(0);
        maybe(w, event.getServerHostname());
        maybe(w, event.getSocketAddressHostname());
        maybe(w, id == null ? null : id.toString());
        maybe(w, event.getPropertiesJson());
        return w.toBytes();
    }

    private static void maybe(Wire.Writer w, @Nullable String text) {
        w.i32(text == null ? 0 : 1).text(text == null ? "" : text);
    }

    private static String json(@Nullable Component reason) {
        return reason == null ? "" : Text.toJson(reason);
    }

    private static @Nullable Component reason(String json) {
        return json.isEmpty() ? null : Text.fromJson(json);
    }

    // Connection. Result the profile to join with and the refusal.
    private static byte[] preLogin(EventIn in) {
        LoginConnection connection = LoginConnection.open(in.in);
        PlayerProfile given = connection.getAuthenticatedProfile();
        String name = Objects.requireNonNull(given.getName());
        UUID id = Objects.requireNonNull(given.getId());
        AsyncPlayerPreLoginEvent event = Hooks.call(in, new AsyncPlayerPreLoginEvent(name,
                connection.getClientAddress().getAddress(), connection.getAddress(), id,
                connection.isTransferred(), given, connection.hostname(), connection));
        PlayerProfile chosen = event.getPlayerProfile();
        if (!chosen.isComplete()) {
            chosen.complete(true);
        }
        String as = chosen.getName() == null ? name : chosen.getName();
        UUID with = chosen.getId() == null ? id : chosen.getId();
        Wire.Writer w = new Wire.Writer().text(as).i64(with.getMostSignificantBits())
                .i64(with.getLeastSignificantBits());
        PlayerProfiles.writeProperties(w, chosen.getProperties());
        AsyncPlayerPreLoginEvent.Result result = event.getLoginResult();
        boolean allowed = result == AsyncPlayerPreLoginEvent.Result.ALLOWED;
        return w.text(allowed ? "" : result.name()).text(allowed ? "" : json(event.kickMessage())).toBytes();
    }

    // Name, id, address and the refusal so far. Result the refusal.
    @SuppressWarnings("deprecation")
    private static byte[] syncPreLogin(EventIn in) {
        String name = in.text();
        UUID id = new UUID(in.i64(), in.i64());
        InetSocketAddress address = in.address();
        PlayerPreLoginEvent event = new PlayerPreLoginEvent(name,
                address == null ? InetAddress.getLoopbackAddress() : address.getAddress(), id);
        String result = in.text();
        Component reason = reason(in.text());
        if (!result.isEmpty()) {
            event.disallow(EventIn.named(PlayerPreLoginEvent.Result.class, result,
                    PlayerPreLoginEvent.Result.KICK_OTHER), reason == null ? Component.empty() : reason);
        }
        Hooks.call(in, event);
        boolean allowed = event.getResult() == PlayerPreLoginEvent.Result.ALLOWED;
        return new Wire.Writer().text(allowed ? "" : event.getResult().name())
                .text(allowed ? "" : json(event.kickMessage())).toBytes();
    }

    // Connection and what the server knows about its player. Result the refusal.
    @SuppressWarnings("deprecation")
    private static byte[] check(EventIn in) {
        boolean configuring = in.flag();
        PlayerConnection connection;
        PlayerProfile profile;
        if (configuring) {
            ConfiguringConnection c = ConfiguringConnection.open(in.in);
            connection = c;
            profile = c.getProfile();
        } else {
            LoginConnection c = LoginConnection.open(in.in);
            connection = c;
            profile = c.getAuthenticatedProfile();
        }
        Component ban = reason(in.text());
        boolean listed = in.flag();
        boolean op = in.flag();
        boolean welcome = in.flag();
        Component ipBan = reason(in.text());
        boolean full = in.flag();
        Component refusal = ban;
        PlayerLoginEvent.Result kind = PlayerLoginEvent.Result.KICK_BANNED;
        if (refusal == null) {
            refusal = unwelcome(in, profile, listed, welcome, op);
            kind = PlayerLoginEvent.Result.KICK_WHITELIST;
        }
        if (refusal == null) {
            refusal = ipBan;
            kind = PlayerLoginEvent.Result.KICK_BANNED;
        }
        if (refusal == null) {
            kind = PlayerLoginEvent.Result.KICK_FULL;
            PlayerServerFullCheckEvent event = Hooks.call(in, new PlayerServerFullCheckEvent(profile,
                    Component.translatable("multiplayer.disconnect.server_full"), full));
            refusal = event.isAllowed() ? null : event.kickMessage();
        }
        if (refusal == null) {
            kind = PlayerLoginEvent.Result.KICK_OTHER;
        }
        PlayerConnectionValidateLoginEvent event = Hooks.call(in,
                new PlayerConnectionValidateLoginEvent(connection, refusal));
        refusal = event.isAllowed() ? null : event.getKickMessage();
        return EventIn.result(refusal != null).text(json(refusal)).text(kind.name()).toBytes();
    }

    private static @Nullable Component unwelcome(EventIn in, PlayerProfile profile, boolean listed, boolean welcome,
            boolean op) {
        Component usual = Component.translatable("multiplayer.disconnect.not_whitelisted");
        ProfileWhitelistVerifyEvent event = Hooks.call(in,
                new ProfileWhitelistVerifyEvent(profile, listed, welcome, op, usual));
        if (event.isWhitelisted()) {
            return null;
        }
        Component said = event.kickMessage();
        return said == null ? usual : said;
    }

    // Connection.
    private static byte[] beginConfigure(EventIn in) {
        Hooks.call(in, new PlayerConnectionInitialConfigureEvent(ConfiguringConnection.open(in.in)));
        return Hooks.NONE;
    }

    /** A player came back to configuration from the game. */
    static byte[] reconfigure(EventIn in) {
        Hooks.call(in, new PlayerConnectionReconfigureEvent(ConfiguringConnection.open(in.in)));
        return Hooks.NONE;
    }

    // Connection and links. Result the links.
    private static byte[] links(EventIn in) {
        ConfiguringConnection connection = ConfiguringConnection.open(in.in);
        PlayerLinksSendEvent event = Hooks.call(in,
                new PlayerLinksSendEvent(connection, MagnetiteServerLinks.read(in.in)));
        return MagnetiteServerLinks.record(event.getLinks());
    }

    // Connection and the text when there is one. Result the text.
    private static byte[] conduct(EventIn in) {
        ConfiguringConnection connection = ConfiguringConnection.open(in.in);
        boolean some = in.flag();
        String text = in.text();
        PlayerCodeOfConductSendEvent event = Hooks.call(in,
                new PlayerCodeOfConductSendEvent(connection, some ? text : null));
        Wire.Writer w = new Wire.Writer();
        maybe(w, event.getCodeOfConduct());
        return w.toBytes();
    }

    // Connection, place and whether the player is new. Result the place.
    private static byte[] entryPlace(EventIn in) {
        ConfiguringConnection connection = ConfiguringConnection.open(in.in);
        Location at = in.rotated();
        boolean fresh = in.flag();
        return place(Hooks.call(in, new AsyncPlayerSpawnLocationEvent(connection, at, fresh)).getSpawnLocation(), in.dim);
    }

    // Player and place. Result the place.
    @SuppressWarnings({"deprecation", "removal"})
    private static byte[] joinPlace(EventIn in) {
        Player player = in.player(in.i32());
        if (player == null) {
            return Hooks.NONE;
        }
        return place(Hooks.call(in, new PlayerSpawnLocationEvent(player, in.rotated())).getSpawnLocation(), in.dim);
    }

    private static byte[] place(Location at, int usual) {
        Wire.Writer w = new Wire.Writer().i32(at.getWorld() instanceof MagnetiteWorld world ? world.rustId() : usual);
        EventIn.dbl(w, at.getX());
        EventIn.dbl(w, at.getY());
        EventIn.dbl(w, at.getZ());
        EventIn.dbl(w, at.getYaw());
        return EventIn.dbl(w, at.getPitch()).toBytes();
    }

    // Name, id and address.
    private static byte[] closed(EventIn in) {
        String name = in.text();
        UUID id = new UUID(in.i64(), in.i64());
        InetSocketAddress address = in.address();
        Hooks.call(in, new PlayerConnectionCloseEvent(id, name,
                address == null ? new InetSocketAddress(InetAddress.getLoopbackAddress(), 0) : address, false));
        return Hooks.NONE;
    }

    // Player, reason and cause. Result the reason.
    private static byte[] kick(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Component reason = Text.fromJson(in.text());
        PlayerKickEvent.Cause cause = EventIn.named(PlayerKickEvent.Cause.class, in.text(),
                PlayerKickEvent.Cause.UNKNOWN);
        Component chosen = player == null ? reason : player.askKick(reason, cause);
        return EventIn.result(chosen == null).text(json(chosen)).toBytes();
    }
}
