package dev.magnetite.bridge.vanilla;

import io.netty.buffer.ByteBuf;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.Type;
import java.util.HashMap;
import java.util.Map;
import java.util.Set;
import net.minecraft.core.RegistryAccess;
import net.minecraft.network.ProtocolInfo;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.PacketFlow;
import net.minecraft.network.protocol.PacketType;
import net.minecraft.network.protocol.common.CommonPacketTypes;
import net.minecraft.network.protocol.configuration.ConfigurationPacketTypes;
import net.minecraft.network.protocol.configuration.ConfigurationProtocols;
import net.minecraft.network.protocol.cookie.CookiePacketTypes;
import net.minecraft.network.protocol.game.GamePacketTypes;
import net.minecraft.network.protocol.game.GameProtocols;
import net.minecraft.network.protocol.handshake.HandshakePacketTypes;
import net.minecraft.network.protocol.handshake.HandshakeProtocols;
import net.minecraft.network.protocol.login.LoginPacketTypes;
import net.minecraft.network.protocol.login.LoginProtocols;
import net.minecraft.network.protocol.ping.PingPacketTypes;
import net.minecraft.network.protocol.status.StatusPacketTypes;
import net.minecraft.network.protocol.status.StatusProtocols;
import net.minecraft.resources.Identifier;
import org.jspecify.annotations.Nullable;

/** The Minecraft codecs of every protocol state and direction, with the packet type of each id. */
final class Protocols {

    static final int HANDSHAKE = 0;
    static final int STATUS = 1;
    static final int LOGIN = 2;
    static final int CONFIGURATION = 3;
    static final int PLAY = 4;
    static final int SERVERBOUND = 0;
    static final int CLIENTBOUND = 1;

    // The packets after which a direction switches to another state.
    private static final Set<String> TERMINAL = Set.of(
            "ClientIntentionPacket", "ClientboundLoginFinishedPacket", "ServerboundLoginAcknowledgedPacket",
            "ClientboundFinishConfigurationPacket", "ServerboundFinishConfigurationPacket",
            "ClientboundStartConfigurationPacket", "ServerboundConfigurationAcknowledgedPacket");
    private static final Map<PacketType<?>, Class<?>> CLASSES = classes();

    /** One state and direction. */
    static final class Table {
        final @Nullable ProtocolInfo<?> info;
        final @Nullable StreamCodec<ByteBuf, Packet<?>> codec;
        final PacketType<?>[] types;
        final Class<?>[] classes;
        final boolean[] terminal;
        final int delimiter;

        @SuppressWarnings({"unchecked", "rawtypes"})
        Table(@Nullable ProtocolInfo<?> info, PacketType<?>[] types, Class<?>[] classes, boolean[] terminal,
                int delimiter) {
            this.info = info;
            this.codec = info == null ? null : (StreamCodec) info.codec();
            this.types = types;
            this.classes = classes;
            this.terminal = terminal;
            this.delimiter = delimiter;
        }

        PacketType<?> type(int id, PacketFlow flow) {
            return id >= 0 && id < types.length ? types[id]
                    : new PacketType<>(flow, Identifier.withDefaultNamespace("unknown_" + id));
        }

        boolean terminal(int id) {
            return id >= 0 && id < terminal.length && terminal[id];
        }

        private int idOf(String simpleName) {
            for (int id = 0; id < classes.length; id++) {
                if (classes[id] != null && classes[id].getSimpleName().equals(simpleName)) {
                    return id;
                }
            }
            return -1;
        }
    }

    final RegistryAccess.Frozen access;
    private final Table[][] tables = new Table[5][2];
    /** Play ids of the packets that open and close menus, looked up once. */
    final int openScreen;
    final int clientClose;
    final int serverClose;
    /** The bundle delimiter frame, the same bytes every time. */
    final byte[] delimiterFrame;

    Protocols(RegistryAccess.Frozen access) {
        this.access = access;
        GameProtocols.Context context = new GameProtocols.Context() {
            @Override
            public boolean hasInfiniteMaterials() {
                // Rust checks creative slots itself, so decoding stays lenient.
                return true;
            }

            @Override
            public boolean canUseCommandBlocks() {
                return true;
            }
        };
        put(HANDSHAKE, SERVERBOUND, HandshakeProtocols.SERVERBOUND, HandshakeProtocols.SERVERBOUND_TEMPLATE.details());
        put(STATUS, SERVERBOUND, StatusProtocols.SERVERBOUND, StatusProtocols.SERVERBOUND_TEMPLATE.details());
        put(STATUS, CLIENTBOUND, StatusProtocols.CLIENTBOUND, StatusProtocols.CLIENTBOUND_TEMPLATE.details());
        put(LOGIN, SERVERBOUND, LoginProtocols.SERVERBOUND, LoginProtocols.SERVERBOUND_TEMPLATE.details());
        put(LOGIN, CLIENTBOUND, LoginProtocols.CLIENTBOUND, LoginProtocols.CLIENTBOUND_TEMPLATE.details());
        put(CONFIGURATION, SERVERBOUND, ConfigurationProtocols.SERVERBOUND,
                ConfigurationProtocols.SERVERBOUND_TEMPLATE.details());
        put(CONFIGURATION, CLIENTBOUND, ConfigurationProtocols.CLIENTBOUND,
                ConfigurationProtocols.CLIENTBOUND_TEMPLATE.details());
        put(PLAY, SERVERBOUND, GameProtocols.SERVERBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(access), context),
                GameProtocols.SERVERBOUND_TEMPLATE.details());
        put(PLAY, CLIENTBOUND, GameProtocols.CLIENTBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(access)),
                GameProtocols.CLIENTBOUND_TEMPLATE.details());
        tables[HANDSHAKE][CLIENTBOUND] = new Table(null, new PacketType<?>[0], new Class<?>[0], new boolean[0], -1);
        Table play = tables[PLAY][CLIENTBOUND];
        openScreen = play.idOf("ClientboundOpenScreenPacket");
        clientClose = play.idOf("ClientboundContainerClosePacket");
        serverClose = tables[PLAY][SERVERBOUND].idOf("ServerboundContainerClosePacket");
        delimiterFrame = new byte[] {(byte) play.delimiter};
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private void put(int state, int dir, ProtocolInfo<?> info, ProtocolInfo.Details details) {
        Map<Integer, PacketType<?>> byId = new HashMap<>();
        details.listPackets((type, id) -> byId.put(id, type));
        int size = byId.keySet().stream().mapToInt(Integer::intValue).max().orElse(-1) + 1;
        PacketType<?>[] types = new PacketType<?>[size];
        Class<?>[] classes = new Class<?>[size];
        boolean[] terminal = new boolean[size];
        int delimiter = -1;
        for (Map.Entry<Integer, PacketType<?>> e : byId.entrySet()) {
            int id = e.getKey();
            types[id] = e.getValue();
            Class<?> c = CLASSES.get(e.getValue());
            classes[id] = c;
            if (c != null) {
                terminal[id] = TERMINAL.contains(c.getSimpleName());
                if (c.getSimpleName().equals("ClientboundBundleDelimiterPacket")) {
                    delimiter = id;
                }
            }
        }
        tables[state][dir] = new Table(info, types, classes, terminal, delimiter);
    }

    Table table(int state, int dir) {
        return tables[state][dir];
    }

    /** Returns the state a direction switches to after one of its terminal packets. */
    static int next(int state, int intent) {
        return switch (state) {
            case HANDSHAKE -> intent == 1 ? STATUS : LOGIN;
            case LOGIN, PLAY -> CONFIGURATION;
            case CONFIGURATION -> PLAY;
            default -> state;
        };
    }

    // The packet class of every packet type, from the generic type of the type constants.
    private static Map<PacketType<?>, Class<?>> classes() {
        Map<PacketType<?>, Class<?>> out = new HashMap<>();
        for (Class<?> holder : new Class<?>[] {GamePacketTypes.class, CommonPacketTypes.class,
                ConfigurationPacketTypes.class, LoginPacketTypes.class, StatusPacketTypes.class,
                HandshakePacketTypes.class, PingPacketTypes.class, CookiePacketTypes.class}) {
            for (Field f : holder.getDeclaredFields()) {
                if (!Modifier.isStatic(f.getModifiers()) || f.getType() != PacketType.class
                        || !(f.getGenericType() instanceof ParameterizedType p)) {
                    continue;
                }
                Type arg = p.getActualTypeArguments()[0];
                Class<?> c = arg instanceof Class<?> k ? k
                        : arg instanceof ParameterizedType q && q.getRawType() instanceof Class<?> k ? k : null;
                try {
                    if (c != null && f.get(null) instanceof PacketType<?> type) {
                        out.put(type, c);
                    }
                } catch (IllegalAccessException e) {
                    // Every constant is public.
                }
            }
        }
        return out;
    }
}
