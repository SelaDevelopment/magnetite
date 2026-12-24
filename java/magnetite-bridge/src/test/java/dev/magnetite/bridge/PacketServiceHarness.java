package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.api.Magnetite;
import dev.magnetite.api.MagnetiteServer;
import dev.magnetite.api.map.MapService;
import dev.magnetite.api.packet.PacketDirection;
import dev.magnetite.api.packet.PacketRegistration;
import dev.magnetite.api.packet.PacketService;
import dev.magnetite.api.packet.PacketType;
import dev.magnetite.api.packet.ProtocolState;
import dev.magnetite.bridge.api.Packets;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Set;
import net.kyori.adventure.key.Key;
import org.bukkit.Bukkit;
import org.bukkit.event.EventPriority;
import org.bukkit.map.MapView;
import org.bukkit.plugin.Plugin;

/** The packet and map services of the Magnetite API. */
final class PacketServiceHarness {

    private static final byte[] ADDRESS = {127, 0, 0, 1, 0x30, 0x39};
    private static final int CLIENTBOUND = 1;

    private final Plugin plugin = Bukkit.getPluginManager().getPlugin("AdapterBase");
    private final MagnetiteServer server = Magnetite.server();
    private final PacketService packets = server.packets();
    private final List<String> heard = new ArrayList<>();

    private PacketServiceHarness() {
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        HookEventHarness.withHostCalls(() -> {
            server.run(() -> {
                PacketServiceHarness h = new PacketServiceHarness();
                h.names();
                h.listeners();
                h.early();
                h.maps();
                return null;
            });
            return null;
        });
    }

    private PacketType type(PacketDirection direction, String name) {
        return packets.type(ProtocolState.PLAY, direction, Key.key(name)).orElseThrow();
    }

    private static byte[] hear(int direction, int id, int... body) {
        return hear(ProtocolState.PLAY, direction, id, body);
    }

    private static byte[] hear(ProtocolState state, int direction, int id, int... body) {
        byte[] bytes = new byte[body.length];
        for (int i = 0; i < body.length; i++) {
            bytes[i] = (byte) body[i];
        }
        return Packets.hear(new Wire.Writer().i32(-7).i64(9).i32(state.ordinal()).i32(direction).i32(id)
                .bytes(ADDRESS).bytes(bytes).toBytes());
    }

    private void names() {
        assertTrue(Magnetite.isMagnetite());
        assertEquals(1, type(PacketDirection.CLIENTBOUND, "sound").id());
        assertEquals(0, type(PacketDirection.SERVERBOUND, "chat").id());
        assertTrue(packets.type(ProtocolState.STATUS, PacketDirection.CLIENTBOUND, Key.key("sound")).isEmpty());
    }

    private void listeners() {
        PacketType sound = type(PacketDirection.CLIENTBOUND, "sound");
        PacketType motion = type(PacketDirection.CLIENTBOUND, "motion");
        assertEquals(0, hear(CLIENTBOUND, 1, 4).length, "nobody listens yet");
        PacketRegistration late = packets.register(plugin, Set.of(sound), EventPriority.HIGH, event -> {
            heard.add("late " + event.isCancelled() + " " + event.payload().get());
            assertEquals(12345, event.address().getPort());
            assertEquals(9, event.connectionId());
        });
        PacketRegistration early = packets.register(plugin, Set.of(sound, motion), EventPriority.LOW, event -> {
            int first = event.payload().get();
            heard.add("early " + event.type().key().value() + " " + first);
            if (first == 1) {
                event.cancel();
            } else if (first == 2) {
                event.replace(ByteBuffer.wrap(new byte[] {8, 9}));
            } else if (first == 3) {
                event.replace(motion, ByteBuffer.wrap(new byte[] {7}));
            } else if (first == 4) {
                throw new IllegalStateException("on purpose");
            }
        });
        assertArrayEquals(new int[] {1, 2}, FakeRust.wanted(CLIENTBOUND));
        assertArrayEquals(new int[0], FakeRust.wanted(0));

        assertArrayEquals(new byte[] {1}, hear(CLIENTBOUND, 1, 1));
        assertArrayEquals(new byte[] {2, 1, 8, 9}, hear(CLIENTBOUND, 1, 2));
        assertArrayEquals(new byte[] {2, 2, 7}, hear(CLIENTBOUND, 1, 3));
        assertEquals(0, hear(CLIENTBOUND, 1, 4).length, "a failing listener changes nothing");
        assertEquals(0, hear(CLIENTBOUND, 2, 5).length);
        assertEquals(List.of("early sound 1", "late true 1", "early sound 2", "late false 8", "early sound 3",
                "late false 7", "early sound 4", "late false 4", "early motion 5"), heard);

        early.unregister();
        assertFalse(early.isActive());
        assertTrue(late.isActive());
        assertArrayEquals(new int[] {1}, FakeRust.wanted(CLIENTBOUND));
        late.unregister();
        assertArrayEquals(new int[0], FakeRust.wanted(CLIENTBOUND));
    }

    // The same number names another packet in another state.
    private void early() {
        PacketType hello = packets.type(ProtocolState.LOGIN, PacketDirection.SERVERBOUND, Key.key("hello"))
                .orElseThrow();
        heard.clear();
        PacketRegistration login = packets.register(plugin, Set.of(hello), event -> {
            heard.add(event.type().state() + " " + event.type().key().value() + " " + event.player());
            event.replace(ByteBuffer.wrap(new byte[] {6}));
        });
        assertArrayEquals(new int[] {0}, FakeRust.wanted(ProtocolState.LOGIN.ordinal(), 0));
        assertArrayEquals(new int[0], FakeRust.wanted(0));
        assertArrayEquals(new byte[] {2, 0, 6}, hear(ProtocolState.LOGIN, 0, 0, 5));
        assertEquals(0, hear(0, 0, 5).length, "nobody listens to chat");
        assertEquals(List.of("LOGIN hello null"), heard);
        login.unregister();
        PacketRegistration every = packets.register(plugin, event -> heard.add(event.type().key().value()));
        assertTrue(every.allPackets() && every.types().contains(hello));
        assertArrayEquals(new int[] {0}, FakeRust.wanted(ProtocolState.LOGIN.ordinal(), 0));
        assertArrayEquals(new int[] {0, 1, 2}, FakeRust.wanted(CLIENTBOUND));
        every.unregister();
        assertArrayEquals(new int[0], FakeRust.wanted(ProtocolState.LOGIN.ordinal(), 0));
    }

    private void maps() {
        MapService maps = server.maps();
        MapView map = Bukkit.createMap(Bukkit.getWorlds().getFirst());
        byte[] picture = new byte[MapService.SIZE * MapService.SIZE];
        Arrays.fill(picture, (byte) 34);
        assertTrue(maps.draw(map, picture));
        assertThrows(IllegalArgumentException.class, () -> maps.draw(map, 120, 0, 9, 1, new byte[9]));
        assertThrows(IllegalArgumentException.class, () -> maps.draw(map, 0, 0, 2, 2, new byte[3]));
        assertThrows(IllegalArgumentException.class, () -> maps.draw(map, -1, 0, 2, 2, new byte[4]));
    }
}
