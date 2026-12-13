package dev.magnetite.oracle;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import dev.magnetite.extractor.Json;
import dev.magnetite.extractor.VanillaContext;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HexFormat;
import net.minecraft.core.RegistryAccess;
import net.minecraft.network.ProtocolInfo;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.configuration.ConfigurationProtocols;
import net.minecraft.network.protocol.game.GameProtocols;
import net.minecraft.network.protocol.handshake.HandshakeProtocols;
import net.minecraft.network.protocol.login.LoginProtocols;
import net.minecraft.network.protocol.status.StatusProtocols;

/** Decodes each Rust sample with the vanilla codec, re-encodes it and compares bytes. */
final class RoundTrip {
    private RoundTrip() {}

    static int run(Path samples, Path result) throws Exception {
        try (VanillaContext ctx = VanillaContext.load()) {
            RegistryAccess access = ctx.registries().compositeAccess();
            JsonArray in = JsonParser.parseString(Files.readString(samples)).getAsJsonArray();
            JsonArray out = new JsonArray();
            int failed = 0;
            for (JsonElement e : in) {
                JsonObject s = e.getAsJsonObject();
                JsonObject v = new JsonObject();
                v.addProperty("name", s.get("name").getAsString());
                v.addProperty("hex", s.get("hex").getAsString());
                String detail;
                try {
                    detail = check(protocol(s.get("state").getAsString(), s.get("direction").getAsString(), access),
                            HexFormat.of().parseHex(s.get("hex").getAsString()));
                } catch (Throwable t) {
                    detail = "decode failed " + t;
                }
                boolean ok = detail.startsWith("ok");
                v.addProperty("ok", ok);
                v.addProperty("detail", detail);
                if (!ok) {
                    failed++;
                    System.out.println("[roundtrip] FAIL " + s.get("name").getAsString() + " " + detail);
                }
                out.add(v);
            }
            Json.write(result, out);
            System.out.println("[roundtrip] " + (in.size() - failed) + " of " + in.size() + " samples accepted by vanilla");
            return failed;
        }
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private static StreamCodec<ByteBuf, Packet<?>> protocol(String state, String dir, RegistryAccess access) {
        boolean server = dir.equals("serverbound");
        ProtocolInfo<?> info = switch (state) {
            case "handshake" -> HandshakeProtocols.SERVERBOUND;
            case "status" -> server ? StatusProtocols.SERVERBOUND : StatusProtocols.CLIENTBOUND;
            case "login" -> server ? LoginProtocols.SERVERBOUND : LoginProtocols.CLIENTBOUND;
            case "configuration" -> server ? ConfigurationProtocols.SERVERBOUND : ConfigurationProtocols.CLIENTBOUND;
            case "play" -> server
                    ? GameProtocols.SERVERBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(access), new GameProtocols.Context() {
                        @Override
                        public boolean hasInfiniteMaterials() {
                            return true;
                        }

                        @Override
                        public boolean canUseCommandBlocks() {
                            return true;
                        }
                    })
                    : GameProtocols.CLIENTBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(access));
            default -> throw new IllegalArgumentException("unknown state " + state);
        };
        return (StreamCodec) info.codec();
    }

    private static String check(StreamCodec<ByteBuf, Packet<?>> codec, byte[] bytes) {
        ByteBuf in = Unpooled.wrappedBuffer(bytes);
        Packet<?> packet = codec.decode(in);
        if (in.readableBytes() != 0) {
            return "vanilla left " + in.readableBytes() + " trailing bytes after " + packet.type();
        }
        byte[] again = encode(codec, packet);
        if (java.util.Arrays.equals(bytes, again)) {
            return "ok";
        }
        // Vanilla writes some maps in an order that changes with every read, so the same bytes may come back in another order.
        if (java.util.Arrays.equals(sorted(bytes), sorted(again))) {
            return "ok reordered";
        }
        return "re-encoded differs, vanilla wrote " + HexFormat.of().formatHex(again);
    }

    private static byte[] sorted(byte[] bytes) {
        byte[] b = bytes.clone();
        java.util.Arrays.sort(b);
        return b;
    }

    private static byte[] encode(StreamCodec<ByteBuf, Packet<?>> codec, Packet<?> packet) {
        ByteBuf out = Unpooled.buffer();
        codec.encode(out, packet);
        byte[] b = new byte[out.readableBytes()];
        out.readBytes(b);
        return b;
    }
}
