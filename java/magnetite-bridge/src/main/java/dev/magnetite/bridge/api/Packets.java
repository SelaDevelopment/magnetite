package dev.magnetite.bridge.api;

import dev.magnetite.api.packet.PacketBuffers;
import dev.magnetite.api.packet.PacketDirection;
import dev.magnetite.api.packet.PacketListener;
import dev.magnetite.api.packet.PacketRegistration;
import dev.magnetite.api.packet.PacketService;
import dev.magnetite.api.packet.PacketType;
import dev.magnetite.api.packet.ProtocolState;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.net.PlayerChannels;
import java.net.InetSocketAddress;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.EnumMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.IntFunction;
import java.util.logging.Level;
import java.util.stream.Collectors;
import net.kyori.adventure.key.Key;
import org.bukkit.entity.Player;
import org.bukkit.event.EventPriority;
import org.bukkit.plugin.IllegalPluginAccessException;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** The packet service. Rust hands over only packets that a listener wants. */
public final class Packets implements PacketService {

    /** The event kind of a packet. */
    public static final int EVENT = 350;

    private static final int CALL = 169;
    private static final int NAMES = 0;
    private static final int WANT = 1;
    private static final int SEND = 2;

    private static final ProtocolState[] STATES = ProtocolState.values();
    private static final PacketDirection[] DIRECTIONS = PacketDirection.values();
    private static final byte[] PASS = {};
    private static final byte[] CANCEL = {1};
    private static final byte REPLACE = 2;

    private static volatile @Nullable Packets current;

    private final IntFunction<? extends @Nullable Player> players;
    private final Map<Key, List<Key>> registries = new ConcurrentHashMap<>();
    private final List<Ear> ears = new ArrayList<>();
    // Listeners by state, direction and packet id.
    private volatile Ear[][][][] wanted = {};
    private volatile @Nullable Map<ProtocolState, Map<PacketDirection, List<PacketType>>> types;

    /** Creates the service of a server that finds online players by entity id. */
    public Packets(IntFunction<? extends @Nullable Player> players) {
        this.players = players;
        current = this;
    }

    /** Runs the listeners of a packet and returns what they decided. */
    public static byte[] hear(byte[] payload) {
        Packets packets = current;
        return packets == null ? PASS : packets.run(new Wire.Reader(payload));
    }

    private byte[] run(Wire.Reader in) {
        int entity = in.i32();
        long connection = in.i64();
        ProtocolState state = STATES[in.i32()];
        PacketDirection direction = in.i32() != 0 ? PacketDirection.CLIENTBOUND : PacketDirection.SERVERBOUND;
        int id = in.i32();
        Ear[][][][] known = wanted;
        if (known.length == 0) {
            return PASS;
        }
        Ear[][] byId = known[state.ordinal()][direction.ordinal()];
        if (id < 0 || id >= byId.length || byId[id].length == 0) {
            return PASS;
        }
        PacketType type = types(state, direction).get(id);
        InetSocketAddress address = PlayerChannels.address(in.bytes());
        PacketCall call = new PacketCall(type, in.bytes(), players.apply(entity), address, connection);
        for (Ear ear : byId[id]) {
            ear.hear(call);
        }
        if (call.isCancelled()) {
            return CANCEL;
        }
        if (!call.isReplaced()) {
            return PASS;
        }
        byte[] packet = packet(call.type(), call.body());
        byte[] out = new byte[packet.length + 1];
        out[0] = REPLACE;
        System.arraycopy(packet, 0, out, 1, packet.length);
        return out;
    }

    private static byte[] packet(PacketType type, byte[] body) {
        ByteBuffer out = ByteBuffer.allocate(PacketBuffers.varIntSize(type.id()) + body.length);
        PacketBuffers.writeVarInt(out, type.id());
        return out.put(body).array();
    }

    static byte[] copy(ByteBuffer payload) {
        byte[] out = new byte[payload.remaining()];
        payload.duplicate().get(out);
        return out;
    }

    private Map<ProtocolState, Map<PacketDirection, List<PacketType>>> all() {
        Map<ProtocolState, Map<PacketDirection, List<PacketType>>> known = types;
        if (known != null) {
            return known;
        }
        Map<ProtocolState, Map<PacketDirection, List<PacketType>>> out = new EnumMap<>(ProtocolState.class);
        HostCall.Result r = HostCall.call(CALL, 0, new Wire.Writer().i32(NAMES).toBytes());
        if (!r.ok()) {
            throw new IllegalStateException("The packet names are not known");
        }
        Wire.Reader in = r.reader();
        for (int left = in.i32(); left > 0; left--) {
            ProtocolState state = ProtocolState.valueOf(in.text().toUpperCase(Locale.ROOT));
            PacketDirection direction = PacketDirection.valueOf(in.text().toUpperCase(Locale.ROOT));
            List<PacketType> list = new ArrayList<>();
            int count = in.i32();
            for (int id = 0; id < count; id++) {
                list.add(new PacketType(state, direction, Key.key(in.text()), id));
            }
            out.computeIfAbsent(state, s -> new EnumMap<>(PacketDirection.class)).put(direction, List.copyOf(list));
        }
        types = out;
        return out;
    }

    @Override
    public List<PacketType> types(ProtocolState state, PacketDirection direction) {
        return all().getOrDefault(state, Map.of()).getOrDefault(direction, List.of());
    }

    @Override
    public Optional<PacketType> type(ProtocolState state, PacketDirection direction, Key key) {
        return types(state, direction).stream().filter(type -> type.key().equals(key)).findFirst();
    }

    @Override
    public Optional<Key> registryKey(Key registry, int id) {
        List<Key> names = registries.computeIfAbsent(registry, Packets::names);
        return id < 0 || id >= names.size() ? Optional.empty() : Optional.of(names.get(id));
    }

    /** Reads registries again after data packs changed. */
    public void forgetRegistries() {
        registries.clear();
    }

    private static List<Key> names(Key registry) {
        List<Key> out = new ArrayList<>();
        byte[] snapshot = Native.registrySnapshot(registry.asString());
        Wire.Reader in = new Wire.Reader(snapshot == null ? PASS : snapshot);
        while (in.hasMore()) {
            out.add(Key.key(in.text()));
            for (int facts = in.i32(); facts > 0; facts--) {
                in.i32();
            }
        }
        return List.copyOf(out);
    }

    @Override
    public PacketRegistration register(Plugin plugin, Set<PacketType> types, EventPriority priority,
            PacketListener listener) {
        return add(new Ear(plugin, Set.copyOf(types), false, priority, listener));
    }

    @Override
    public PacketRegistration register(Plugin plugin, PacketListener listener) {
        Set<PacketType> every = all().values().stream().flatMap(state -> state.values().stream())
                .flatMap(List::stream).collect(Collectors.toUnmodifiableSet());
        return add(new Ear(plugin, every, true, EventPriority.NORMAL, listener));
    }

    private Ear add(Ear ear) {
        if (!ear.plugin.isEnabled()) {
            throw new IllegalPluginAccessException(ear.plugin.getName() + " is not enabled and cannot listen to packets");
        }
        synchronized (ears) {
            ears.add(ear);
            ears.sort(Comparator.comparing(Ear::priority));
            apply();
        }
        return ear;
    }

    /** Removes the listeners of a plugin. */
    public void release(Plugin plugin) {
        synchronized (ears) {
            if (ears.removeIf(ear -> ear.plugin == plugin)) {
                apply();
            }
        }
    }

    // Tells Rust which packets to hand over.
    private void apply() {
        Ear[][][][] next = new Ear[STATES.length][DIRECTIONS.length][][];
        List<byte[]> calls = new ArrayList<>();
        for (ProtocolState state : STATES) {
            for (PacketDirection direction : DIRECTIONS) {
                List<PacketType> all = types(state, direction);
                Ear[][] byId = new Ear[all.size()][];
                List<Integer> ids = new ArrayList<>();
                for (PacketType type : all) {
                    byId[type.id()] = ears.stream().filter(ear -> ear.types.contains(type)).toArray(Ear[]::new);
                    if (byId[type.id()].length > 0) {
                        ids.add(type.id());
                    }
                }
                next[state.ordinal()][direction.ordinal()] = byId;
                Wire.Writer w = new Wire.Writer().i32(WANT).i32(state.ordinal())
                        .i32(direction == PacketDirection.CLIENTBOUND ? 1 : 0).i32(ids.size());
                ids.forEach(w::i32);
                calls.add(w.toBytes());
            }
        }
        // Rust sends no packet that has no listeners here yet.
        wanted = next;
        calls.forEach(call -> HostCall.call(CALL, 0, call));
    }

    @Override
    public void send(Player player, PacketType type, ByteBuffer payload) {
        if (type.state() != ProtocolState.PLAY || type.direction() != PacketDirection.CLIENTBOUND) {
            throw new IllegalArgumentException("Cannot send " + type + " to a player in the game");
        }
        Wire.Writer w = new Wire.Writer().i32(SEND).i32(player.getEntityId()).bytes(packet(type, copy(payload)));
        if (!HostCall.call(CALL, 0, w.toBytes()).ok()) {
            throw new IllegalArgumentException("Plugins cannot send " + type);
        }
    }

    /** One registered listener. */
    private final class Ear implements PacketRegistration {
        private final Plugin plugin;
        private final Set<PacketType> types;
        private final boolean all;
        private final EventPriority priority;
        private final PacketListener listener;

        Ear(Plugin plugin, Set<PacketType> types, boolean all, EventPriority priority, PacketListener listener) {
            this.plugin = plugin;
            this.types = types;
            this.all = all;
            this.priority = priority;
            this.listener = listener;
        }

        // A listener that fails does not stop the others.
        void hear(PacketCall call) {
            PluginCosts.Span span = PluginCosts.begin(plugin.getName(), PluginCosts.Kind.OTHER);
            try {
                listener.onPacket(call);
            } catch (Throwable t) {
                plugin.getLogger().log(Level.SEVERE, "Could not handle the packet " + call.type().key().asString(), t);
            } finally {
                PluginCosts.end(span);
            }
        }

        @Override
        public Plugin plugin() {
            return plugin;
        }

        @Override
        public Set<PacketType> types() {
            return types;
        }

        @Override
        public boolean allPackets() {
            return all;
        }

        @Override
        public EventPriority priority() {
            return priority;
        }

        @Override
        public boolean isActive() {
            synchronized (ears) {
                return ears.contains(this);
            }
        }

        @Override
        public void unregister() {
            synchronized (ears) {
                if (ears.remove(this)) {
                    apply();
                }
            }
        }
    }
}
