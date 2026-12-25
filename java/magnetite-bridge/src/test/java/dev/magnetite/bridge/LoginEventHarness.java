package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.event.player.PlayerConnectionCloseEvent;
import com.destroystokyo.paper.event.player.PlayerHandshakeEvent;
import com.destroystokyo.paper.event.profile.ProfileWhitelistVerifyEvent;
import dev.magnetite.bridge.entity.PlayerProfiles;
import dev.magnetite.bridge.server.Text;
import io.papermc.paper.connection.PlayerLoginConnection;
import io.papermc.paper.event.connection.PlayerConnectionValidateLoginEvent;
import io.papermc.paper.event.connection.configuration.PlayerCodeOfConductSendEvent;
import io.papermc.paper.event.connection.configuration.PlayerConnectionInitialConfigureEvent;
import io.papermc.paper.event.connection.configuration.PlayerConnectionReconfigureEvent;
import io.papermc.paper.event.player.AsyncPlayerSpawnLocationEvent;
import io.papermc.paper.event.player.PlayerServerFullCheckEvent;
import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.net.URI;
import java.util.List;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.ServerLinks;
import org.bukkit.event.player.AsyncPlayerPreLoginEvent;
import org.bukkit.event.player.PlayerKickEvent;
import org.bukkit.event.player.PlayerLinksSendEvent;
import org.bukkit.event.player.PlayerPreLoginEvent;
import org.bukkit.plugin.Plugin;
import org.spigotmc.event.player.PlayerSpawnLocationEvent;

/** Payloads of the login and connection events as Rust builds them. */
@SuppressWarnings({"deprecation", "removal"})
final class LoginEventHarness extends BodyEventHarness {

    private static final UUID MALLORY = new UUID(1, 2);
    private static final int CONNECTION = 900;

    private PlayerLoginConnection login;

    private LoginEventHarness(HookEventHarness.OnServer server, Plugin plugin) {
        super(server, plugin);
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        LoginEventHarness h = new LoginEventHarness(server, Bukkit.getPluginManager().getPlugin("AdapterBase"));
        try {
            h.handshakes();
            h.preLogins();
            h.checks();
            h.configuration();
            h.places();
            h.ends();
        } finally {
            h.forget();
        }
    }

    private static Wire.Writer caller() {
        Wire.Writer w = new Wire.Writer().i32(CONNECTION).text("Mallory").i64(1).i64(2);
        PlayerProfiles.writeProperties(w, List.of());
        return w.i32(1).text("10.0.0.7").i32(4000).i32(1).text("127.0.0.1").i32(5000).i32(0)
                .text("play.example").i32(1).text("mallory").i64(7).i64(8).i64(0);
    }

    private static Wire.Writer world() {
        return new Wire.Writer().i32(0);
    }

    private static Wire.Writer configuring() {
        return world().raw(caller().toBytes()).text("vanilla").text("en_us").i32(8).i32(0).i32(1).i32(127).i32(1)
                .i32(0).i32(1).i32(0).i32(0);
    }

    private static Wire.Writer place(Wire.Writer w, double... values) {
        for (double v : values) {
            w.i64(Double.doubleToLongBits(v));
        }
        return w;
    }

    private static double f64(Wire.Reader in) {
        return Double.longBitsToDouble(in.i64());
    }

    // Login events run on the thread of the connection.
    private static byte[] onNetwork(int kind, Wire.Writer payload) {
        byte[] bytes = payload.toBytes();
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment out = arena.allocate(512);
            int n = Upcalls.event(kind, arena.allocateFrom(JAVA_BYTE, bytes), bytes.length, out, 512);
            return n <= 0 ? new byte[0] : out.asSlice(0, n).toArray(JAVA_BYTE);
        }
    }

    private static Wire.Reader whole(byte[] answer) {
        return new Wire.Reader(answer);
    }

    private void handshakes() throws Exception {
        Wire.Writer shake = world().text("play.example\0" + "10.0.0.7").text("127.0.0.1").i32(1);
        on(PlayerHandshakeEvent.class, e -> {
            seen.add(e.getOriginalSocketAddressHostname() + " " + e.isCancelled());
            e.setServerHostname("play.example");
            e.setUniqueId(MALLORY);
        });
        byte[] answer = onNetwork(310, shake);
        assertEquals(0, answer[0]);
        Wire.Reader out = rest(answer);
        assertEquals(0, out.i32());
        assertEquals(1, out.i32());
        assertEquals("play.example", out.text());
        assertEquals(0, out.i32());
        assertEquals("", out.text());
        assertEquals(1, out.i32());
        assertEquals(MALLORY.toString(), out.text());
        on(PlayerHandshakeEvent.class, e -> {
            e.setFailed(true);
            e.failMessage(Component.text("Wrong door"));
        });
        out = rest(onNetwork(310, shake));
        assertEquals(1, out.i32());
        assertEquals(Component.text("Wrong door"), Text.fromJson(out.text()));
        expect("127.0.0.1 false", "127.0.0.1 false");
    }

    private void preLogins() throws Exception {
        on(AsyncPlayerPreLoginEvent.class, e -> {
            login = e.getConnection();
            seen.add(e.getName() + " " + e.getAddress().getHostAddress() + " " + e.getRawAddress().getHostAddress()
                    + " " + e.getHostname() + " " + e.isTransferred() + " " + e.isAsynchronous());
            e.setPlayerProfile(Bukkit.createProfile(new UUID(3, 4), "Renamed"));
        });
        Wire.Reader out = whole(onNetwork(311, world().raw(caller().toBytes())));
        assertEquals("Renamed", out.text());
        assertEquals(new UUID(3, 4), new UUID(out.i64(), out.i64()));
        assertEquals(0, out.i32());
        assertEquals("", out.text());
        assertTrue(login.isConnected());
        assertEquals(MALLORY, login.getAuthenticatedProfile().getId());
        assertEquals(new UUID(7, 8), login.getUnsafeProfile().getId());
        assertEquals("mallory", login.getUnsafeProfile().getName());

        on(AsyncPlayerPreLoginEvent.class,
                e -> e.disallow(AsyncPlayerPreLoginEvent.Result.KICK_BANNED, Component.text("no")));
        Thread.currentThread().setContextClassLoader(null);
        out = whole(onNetwork(311, world().raw(caller().toBytes())));
        out.text();
        out.i64();
        out.i64();
        out.i32();
        assertEquals("KICK_BANNED", out.text());
        assertEquals(Upcalls.class.getClassLoader(), Thread.currentThread().getContextClassLoader());
        assertEquals(Component.text("no"), Text.fromJson(out.text()));

        on(PlayerPreLoginEvent.class, e -> {
            seen.add(e.getResult() + " " + e.getAddress().getHostAddress());
            e.allow();
        });
        out = whole(fire(312, world().text("Mallory").i64(1).i64(2).i32(1).text("10.0.0.7").i32(4000)
                .text("KICK_BANNED").text("\"no\"")));
        assertEquals("", out.text());
        String first = "Mallory 10.0.0.7 127.0.0.1 play.example true true";
        expect(first, first, "KICK_BANNED 10.0.0.7");
    }

    private static Wire.Writer facts(Wire.Writer w, String ban, boolean welcome, boolean full) {
        return w.text(ban).i32(1).i32(0).i32(welcome ? 1 : 0).text("").i32(full ? 1 : 0);
    }

    private void checks() throws Exception {
        Wire.Writer plain = world().i32(0).raw(caller().toBytes());
        on(ProfileWhitelistVerifyEvent.class, e -> {
            seen.add("listed " + e.isWhitelisted() + " " + e.isWhitelistEnabled() + " " + e.isOp());
            e.setWhitelisted(true);
        });
        on(PlayerServerFullCheckEvent.class, e -> {
            seen.add("room " + e.isAllowed());
            e.allow(true);
        });
        on(PlayerConnectionValidateLoginEvent.class, e -> seen.add("enter " + e.isAllowed()));
        assertEquals(0, fire(313, facts(plain, "", false, true))[0]);
        expect("listed false true false", "room false", "enter true");

        // A ban skips the other two checks.
        Wire.Writer banned = world().i32(0).raw(caller().toBytes());
        byte[] answer = fire(313, facts(banned, "\"Banned\"", true, false));
        assertEquals(1, answer[0]);
        assertEquals(Component.text("Banned"), Text.fromJson(rest(answer).text()));
        expect("enter false");

        on(PlayerConnectionValidateLoginEvent.class, PlayerConnectionValidateLoginEvent::allow);
        banned = world().i32(0).raw(caller().toBytes());
        assertEquals(0, fire(313, facts(banned, "\"Banned\"", true, false))[0]);
        expect("enter false");
    }

    private void configuration() throws Exception {
        on(PlayerConnectionInitialConfigureEvent.class, e -> seen.add("begin "
                + e.getConnection().getClientBrandName() + " " + e.isAsynchronous()));
        onNetwork(314, configuring());
        assertTrue(login.isConnected(), "the connection lives on in its next phase");

        on(PlayerLinksSendEvent.class, e -> {
            seen.add("links " + e.getLinks().getLinks().size());
            e.getLinks().addLink(ServerLinks.Type.WEBSITE, URI.create("https://example.com/"));
        });
        Wire.Reader out = whole(fire(315, configuring().i32(1).i32(-1).text("\"Rules\"")
                .text("https://example.com/rules")));
        assertEquals(2, out.i32());
        assertEquals(-1, out.i32());
        assertEquals(Component.text("Rules"), Text.fromJson(out.text()));
        assertEquals("https://example.com/rules", out.text());
        assertEquals(ServerLinks.Type.WEBSITE.ordinal(), out.i32());

        on(PlayerCodeOfConductSendEvent.class, e -> {
            seen.add("conduct " + e.getCodeOfConduct());
            e.setCodeOfConduct(e.getCodeOfConduct() == null ? "Be kind" : null);
        });
        out = whole(fire(316, configuring().i32(0).text("")));
        assertEquals(1, out.i32());
        assertEquals("Be kind", out.text());
        assertEquals(0, whole(fire(316, configuring().i32(1).text("Rules"))).i32());
        expect("begin vanilla true", "links 1", "conduct null", "conduct Rules");

        on(PlayerConnectionReconfigureEvent.class, e -> {
            seen.add("back " + e.getConnection().getProfile().getName() + " " + e.isAsynchronous());
            e.getConnection().completeReconfiguration();
        });
        fire(344, configuring());
        expect("back Mallory false");
    }

    private void places() throws Exception {
        on(AsyncPlayerSpawnLocationEvent.class, e -> {
            seen.add(e.isNewPlayer() + " " + e.getSpawnLocation().getBlockX());
            e.setSpawnLocation(e.getSpawnLocation().add(10, 0, 0));
        });
        Wire.Reader out = whole(onNetwork(317, place(configuring(), 1.5, 64, 2.5, 90, 10).i32(1)));
        assertEquals(0, out.i32());
        assertEquals(11.5, f64(out));
        assertEquals(64, f64(out));
        assertEquals(2.5, f64(out));
        assertEquals(90, f64(out));

        on(PlayerSpawnLocationEvent.class, e -> {
            seen.add(e.getPlayer().getName() + " " + e.getSpawnLocation().getPitch());
            e.setSpawnLocation(Bukkit.getWorlds().get(1).getSpawnLocation());
        });
        out = whole(fire(318, place(world().i32(STEVE), 1.5, 64, 2.5, 90, 10)));
        assertEquals(1, out.i32());
        expect("true 1", "Steve 10.0");
    }

    private void ends() throws Exception {
        on(PlayerConnectionCloseEvent.class, e -> seen.add(e.getPlayerName() + " "
                + e.getIpAddress().getHostAddress() + " " + e.isAsynchronous()));
        fire(319, world().text("Mallory").i64(1).i64(2).i32(1).text("10.0.0.7").i32(4000));
        on(PlayerKickEvent.class, e -> {
            seen.add(e.getPlayer().getName() + " " + e.getCause());
            e.reason(Component.text("later"));
        });
        byte[] answer = fire(320, world().i32(STEVE).text("\"now\"").text("FLYING_PLAYER"));
        assertEquals(0, answer[0]);
        assertEquals(Component.text("later"), Text.fromJson(rest(answer).text()));
        on(PlayerKickEvent.class, e -> e.setCancelled(true));
        assertEquals(1, fire(320, world().i32(STEVE).text("\"now\"").text("FLYING_PLAYER"))[0]);
        expect("Mallory 10.0.0.7 false", "Steve FLYING_PLAYER", "Steve FLYING_PLAYER");
        // Rust says that the connection is gone.
        onNetwork(154, new Wire.Writer().i32(CONNECTION).i32(2));
        assertFalse(login.isConnected());
    }
}
