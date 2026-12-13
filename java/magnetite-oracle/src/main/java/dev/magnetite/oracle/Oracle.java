package dev.magnetite.oracle;

import com.google.gson.JsonObject;
import com.mojang.authlib.GameProfile;
import dev.magnetite.extractor.Json;
import dev.magnetite.extractor.VanillaContext;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import java.lang.reflect.Field;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.EnumSet;
import java.util.HexFormat;
import java.util.List;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;
import java.util.function.BiConsumer;
import java.util.function.Consumer;
import net.minecraft.ChatFormatting;
import net.minecraft.core.BlockPos;
import net.minecraft.core.GlobalPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.configuration.ClientboundUpdateEnabledFeaturesPacket;
import net.minecraft.network.protocol.game.ClientboundAddEntityPacket;
import net.minecraft.network.protocol.game.ClientboundEntityPositionSyncPacket;
import net.minecraft.network.protocol.game.ClientboundGameEventPacket;
import net.minecraft.network.protocol.game.ClientboundLoginPacket;
import net.minecraft.network.protocol.game.ClientboundMoveEntityPacket;
import net.minecraft.network.protocol.game.ClientboundPlayerAbilitiesPacket;
import net.minecraft.network.protocol.game.ClientboundPlayerInfoUpdatePacket;
import net.minecraft.network.protocol.game.ClientboundPlayerPositionPacket;
import net.minecraft.network.protocol.game.ClientboundSetDefaultSpawnPositionPacket;
import net.minecraft.network.protocol.game.ClientboundSystemChatPacket;
import net.minecraft.network.protocol.game.CommonPlayerSpawnInfo;
import net.minecraft.network.protocol.game.VecDelta;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.entity.PositionMoveRotation;
import net.minecraft.world.entity.PositionPath;
import net.minecraft.world.entity.Relative;
import net.minecraft.world.entity.player.Abilities;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.level.storage.LevelData;
import net.minecraft.world.phys.Vec3;

/** Encodes fixed sample packets with vanilla codecs and writes their body bytes as hex. */
public final class Oracle {
    /** Shared sample UUID. */
    static final UUID SAMPLE = UUID.fromString("069a79f4-44e9-4726-a5be-fca90e38aaf5");

    private Oracle() {}

    /** Entry point. */
    public static void main(String[] args) throws Exception {
        if (args.length == 3 && args[0].equals("roundtrip")) {
            System.exit(RoundTrip.run(Path.of(args[1]), Path.of(args[2])) == 0 ? 0 : 1);
        }
        // Each tool is a class with a static run method, found by name.
        if (args.length >= 2 && args[0].equals("tool")) {
            Class<?> tool = Class.forName("dev.magnetite.oracle.tools." + args[1]);
            tool.getMethod("run", String[].class).invoke(null, (Object) Arrays.copyOfRange(args, 2, args.length));
            return;
        }
        Path out = Path.of(args[0]);
        try (VanillaContext ctx = VanillaContext.load()) {
            RegistryAccess access = ctx.registries().compositeAccess();
            JsonObject cases = new JsonObject();
            BiConsumer<String, Consumer<RegistryFriendlyByteBuf>> add = (name, writer) -> {
                RegistryFriendlyByteBuf buf = new RegistryFriendlyByteBuf(Unpooled.buffer(), access);
                writer.accept(buf);
                cases.addProperty(name, hex(buf));
            };

            var dimType = access.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD);
            add.accept("login", b -> ClientboundLoginPacket.STREAM_CODEC.encode(b, new ClientboundLoginPacket(
                    7, false, Set.of(Level.OVERWORLD), 100, 10, 8, false, true, false,
                    new CommonPlayerSpawnInfo(dimType, Level.OVERWORLD, 12345L, GameType.CREATIVE, Optional.empty(),
                            false, true, Optional.empty(), 0, 63),
                    true, false)));

            add.accept("add_entity", b -> ClientboundAddEntityPacket.STREAM_CODEC.encode(b, new ClientboundAddEntityPacket(
                    42, SAMPLE, 1.5, 64.0, -2.25, 30f, 90f, EntityTypes.PLAYER, 0, new Vec3(0.5, -0.25, 0.1), 45.0)));

            add.accept("move_entity_pos", b -> ClientboundMoveEntityPacket.Pos.STREAM_CODEC.encode(b,
                    new ClientboundMoveEntityPacket.Pos(42, new VecDelta.Linear((short) 100, (short) -50, (short) 4096), true)));
            add.accept("move_entity_pos_rot", b -> ClientboundMoveEntityPacket.PosRot.STREAM_CODEC.encode(b,
                    new ClientboundMoveEntityPacket.PosRot(42, new VecDelta.Linear((short) 1, (short) 2, (short) 3), (byte) 64, (byte) -10, false)));

            add.accept("entity_position_sync", b -> ClientboundEntityPositionSyncPacket.STREAM_CODEC.encode(b,
                    new ClientboundEntityPositionSyncPacket(42, new PositionPath.Linear(new Vec3(1.5, 64.0, -2.25)), 90f, 30f, true)));

            add.accept("player_position", b -> ClientboundPlayerPositionPacket.STREAM_CODEC.encode(b,
                    new ClientboundPlayerPositionPacket(5, new PositionMoveRotation(new Vec3(0.5, 65.0, 0.5), Vec3.ZERO, 0f, 0f), Set.of())));
            add.accept("player_position_relative_rot", b -> ClientboundPlayerPositionPacket.STREAM_CODEC.encode(b,
                    new ClientboundPlayerPositionPacket(6, new PositionMoveRotation(new Vec3(1, 2, 3), Vec3.ZERO, 0f, 0f), Set.of(Relative.X_ROT, Relative.Y_ROT))));

            add.accept("game_event", b -> ClientboundGameEventPacket.STREAM_CODEC.encode(b,
                    new ClientboundGameEventPacket(ClientboundGameEventPacket.LEVEL_CHUNKS_LOAD_START, 0f)));

            add.accept("system_chat_plain", b -> ClientboundSystemChatPacket.STREAM_CODEC.encode(b,
                    new ClientboundSystemChatPacket(Component.literal("hello"), false)));
            add.accept("system_chat_styled", b -> ClientboundSystemChatPacket.STREAM_CODEC.encode(b,
                    new ClientboundSystemChatPacket(Component.literal("hi").withStyle(ChatFormatting.GOLD, ChatFormatting.BOLD), true)));

            add.accept("set_default_spawn_position", b -> ClientboundSetDefaultSpawnPositionPacket.STREAM_CODEC.encode(b,
                    new ClientboundSetDefaultSpawnPositionPacket(new LevelData.RespawnData(GlobalPos.of(Level.OVERWORLD, new BlockPos(0, 64, 0)), 0f, 0f))));

            Abilities abilities = new Abilities();
            abilities.invulnerable = true;
            abilities.mayfly = true;
            abilities.instabuild = true;
            add.accept("player_abilities", b -> ClientboundPlayerAbilitiesPacket.STREAM_CODEC.encode(b, new ClientboundPlayerAbilitiesPacket(abilities)));

            add.accept("player_info_update", b -> ClientboundPlayerInfoUpdatePacket.STREAM_CODEC.encode(b, playerInfo()));

            add.accept("update_enabled_features", b -> ClientboundUpdateEnabledFeaturesPacket.STREAM_CODEC.encode(b,
                    new ClientboundUpdateEnabledFeaturesPacket(FeatureFlags.REGISTRY.toNames(FeatureFlags.VANILLA_SET))));

            PalettedContainerFactory factory = PalettedContainerFactory.create(access);
            add.accept("section_air", b -> new LevelChunkSection(factory).write(b));
            add.accept("section_stone", b -> section(factory, (x, y, z) -> Blocks.STONE.defaultBlockState()).write(b));
            add.accept("section_flat", b -> section(factory, (x, y, z) -> switch (y) {
                case 0 -> Blocks.BEDROCK.defaultBlockState();
                case 1, 2 -> Blocks.DIRT.defaultBlockState();
                case 3 -> Blocks.GRASS_BLOCK.defaultBlockState();
                default -> Blocks.AIR.defaultBlockState();
            }).write(b));

            Json.write(out.resolve("oracle.json"), cases);
        }
    }

    interface BlockAt {
        BlockState at(int x, int y, int z);
    }

    /** Fills a section in y, z, x order. */
    static LevelChunkSection section(PalettedContainerFactory factory, BlockAt f) {
        LevelChunkSection s = new LevelChunkSection(factory);
        for (int y = 0; y < 16; y++) {
            for (int z = 0; z < 16; z++) {
                for (int x = 0; x < 16; x++) {
                    BlockState state = f.at(x, y, z);
                    if (!state.isAir()) {
                        s.setBlockState(x, y, z, state, false);
                    }
                }
            }
        }
        return s;
    }

    /** Builds a player info packet without a live player. */
    static ClientboundPlayerInfoUpdatePacket playerInfo() {
        try {
            var packet = new ClientboundPlayerInfoUpdatePacket(EnumSet.of(
                    ClientboundPlayerInfoUpdatePacket.Action.ADD_PLAYER,
                    ClientboundPlayerInfoUpdatePacket.Action.UPDATE_GAME_MODE,
                    ClientboundPlayerInfoUpdatePacket.Action.UPDATE_LISTED,
                    ClientboundPlayerInfoUpdatePacket.Action.UPDATE_LATENCY), List.of());
            var entry = new ClientboundPlayerInfoUpdatePacket.Entry(SAMPLE, new GameProfile(SAMPLE, "Steve"), true, 25,
                    GameType.CREATIVE, null, false, 0, null);
            set(packet, "entries", List.of(entry));
            return packet;
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    private static void set(Object o, String field, Object value) throws ReflectiveOperationException {
        Field f = o.getClass().getDeclaredField(field);
        f.setAccessible(true);
        f.set(o, value);
    }

    private static String hex(ByteBuf buf) {
        byte[] b = new byte[buf.readableBytes()];
        buf.readBytes(b);
        return HexFormat.of().formatHex(b);
    }
}
