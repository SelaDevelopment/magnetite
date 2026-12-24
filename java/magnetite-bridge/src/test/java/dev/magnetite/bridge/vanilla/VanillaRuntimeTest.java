package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.profile.CraftPlayerProfile;
import dev.magnetite.bridge.net.Batch;
import dev.magnetite.bridge.net.FrameSink;
import dev.magnetite.bridge.net.Frames;
import dev.magnetite.bridge.net.PacketInterest;
import dev.magnetite.bridge.net.PacketLayer;
import dev.magnetite.bridge.net.PlayerChannel;
import dev.magnetite.bridge.net.PlayerChannels;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import io.netty.channel.ChannelHandlerContext;
import io.netty.handler.codec.DecoderException;
import io.papermc.paper.world.PaperWorldLoader;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.net.InetSocketAddress;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.network.Connection;
import net.minecraft.network.VarInt;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.common.ServerboundKeepAlivePacket;
import net.minecraft.network.protocol.game.ClientboundAddEntityPacket;
import net.minecraft.network.protocol.game.ClientboundRotateHeadPacket;
import net.minecraft.network.protocol.game.ClientboundSetEntityDataPacket;
import net.minecraft.network.syncher.EntityDataSerializers;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.resources.Identifier;
import net.minecraft.server.level.ServerChunkCache;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.network.ServerCommonPacketListenerImpl;
import net.minecraft.util.thread.BlockableEventLoop;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.AnvilMenu;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.enchantment.Enchantments;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.WorldDimensions;
import net.minecraft.world.level.levelgen.WorldGenSettings;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.storage.SavedDataStorage;
import org.bukkit.Material;
import org.bukkit.craftbukkit.CraftServer;
import org.bukkit.craftbukkit.block.data.CraftBlockData;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.craftbukkit.inventory.view.CraftAnvilView;
import org.bukkit.event.entity.CreatureSpawnEvent.SpawnReason;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;

/** Runs the real Minecraft classes with the registries of the Rust server. */
@Tag("vanilla")
class VanillaRuntimeTest {

    @Test
    void registriesHoldWhatRustSends() {
        assertTrue(VanillaRuntime.registries().lookupOrThrow(Registries.ENCHANTMENT)
                .get(Enchantments.SHARPNESS).isPresent());
    }

    @Test
    void stacksSurviveTheNetworkForm() {
        ItemStack sword = new ItemStack(BuiltInRegistries.ITEM.getValue(Identifier.withDefaultNamespace("diamond_sword")));
        sword.set(DataComponents.CUSTOM_NAME, Component.literal("Blade"));
        ItemStack back = Items.toMinecraft(Items.bytes(sword));
        assertTrue(ItemStack.matches(sword, back));
        assertEquals("Blade", back.getHoverName().getString());
        assertTrue(Items.toMinecraft(Items.bytes(ItemStack.EMPTY)).isEmpty());
    }

    @Test
    void aPacketAPluginReadsReachesTheServer() throws ReflectiveOperationException, InterruptedException {
        BlockingQueue<byte[]> frames = new LinkedBlockingQueue<>();
        PacketLayer before = PlayerChannels.layer();
        PlayerChannels.useLayer(new VanillaLayer());
        try {
            PlayerChannels.useSink((connection, kind, value, sent) -> {
                if (kind == FrameSink.TO_SERVER) {
                    sent.forEach(frame -> frames.add(ByteBufUtil.getBytes(frame)));
                }
            });
            PlayerChannel channel = PlayerChannels.passive(77, new InetSocketAddress("127.0.0.1", 50000), 5, false, false);
            Class<?>[] wanted = {ChannelHandlerContext.class, Packet.class};
            Method read = Arrays.stream(Connection.class.getDeclaredMethods())
                    .filter(method -> Arrays.equals(method.getParameterTypes(), wanted))
                    .findFirst()
                    .orElseThrow();
            read.setAccessible(true);
            read.invoke(channel.packetHandler(), null, new ServerboundKeepAlivePacket(42));
            byte[] frame = frames.poll(5, TimeUnit.SECONDS);
            assertNotNull(frame);
            assertEquals(42, ByteBuffer.wrap(frame).getLong(frame.length - Long.BYTES));
        } finally {
            PlayerChannels.useLayer(before);
        }
    }

    @Test
    void aPacketWithBytesLeftOverEndsTheConnection() {
        Protocols.Table play = VanillaRuntime.protocols().table(Protocols.PLAY, Protocols.SERVERBOUND);
        byte id = (byte) Arrays.asList(play.classes).indexOf(ServerboundKeepAlivePacket.class);
        byte[] whole = {id, 0, 0, 0, 0, 0, 0, 0, 42};
        PacketInterest.wantAll();
        PacketLayer.Session session = new VanillaLayer().session(true);
        assertEquals(42, ((ServerboundKeepAlivePacket) session.fromClient(Unpooled.wrappedBuffer(whole))).getId());
        for (int length : new int[] {whole.length - 1, whole.length + 1}) {
            byte[] frame = Arrays.copyOf(whole, length);
            assertThrows(DecoderException.class, () -> session.fromClient(Unpooled.wrappedBuffer(frame)));
        }
    }

    @Test
    void theListenerOfAWaitingPlayerSendsPackets() throws InterruptedException {
        BlockingQueue<byte[]> frames = new LinkedBlockingQueue<>();
        PacketLayer before = PlayerChannels.layer();
        PlayerChannels.useLayer(new VanillaLayer());
        try {
            PlayerChannels.useSink((connection, kind, value, sent) -> {
                if (kind == FrameSink.TO_CLIENT) {
                    sent.forEach(frame -> frames.add(ByteBufUtil.getBytes(frame)));
                }
            });
            PlayerChannel channel = PlayerChannels.passive(78, new InetSocketAddress("127.0.0.1", 50000), 5, false, false);
            Connection connection = (Connection) channel.packetHandler();
            ServerCommonPacketListenerImpl listener = PlayerChannels.layer().pending(connection,
                    new CraftPlayerProfile(new UUID(1, 2), "Alex"));
            assertSame(listener, connection.getPacketListener());
            assertSame(channel, listener.connection.channel);
            assertEquals(0, listener.latency());
            listener.disconnect(Component.nullToEmpty("Bye"));
            byte[] frame = frames.poll(5, TimeUnit.SECONDS);
            assertNotNull(frame);
            assertTrue(new String(frame, StandardCharsets.UTF_8).contains("Bye"));
            assertTrue(channel.closeFuture().await(5, TimeUnit.SECONDS));
        } finally {
            PlayerChannels.useLayer(before);
        }
    }

    @Test
    void playersNearShareOnePacketAndKeepItsChanges() throws ReflectiveOperationException {
        Protocols.Table play = VanillaRuntime.protocols().table(Protocols.PLAY, Protocols.CLIENTBOUND);
        int id = Arrays.asList(play.classes).indexOf(ClientboundRotateHeadPacket.class);
        ByteBuf frame = VarInt.write(Unpooled.buffer(), id).writeByte(7).writeByte(3);
        byte[] batch = ByteBufUtil.getBytes(Unpooled.buffer().writeIntLE(frame.readableBytes()).writeBytes(frame.duplicate()));
        PacketInterest.wantAll();
        VanillaLayer layer = new VanillaLayer();
        PacketLayer.Session one = layer.session(true);
        PacketLayer.Session two = layer.session(true);
        Batch first = one.forClient(Frames.of(batch), true);
        Object packet = first.packet(0);
        assertSame(packet, two.forClient(Frames.of(batch), true).packet(0));
        assertTrue(first.isWide(0));
        List<ByteBuf> out = new ArrayList<>();
        assertTrue(one.clientFrames(packet, out));
        assertEquals(frame, out.get(0));
        Field yaw = ClientboundRotateHeadPacket.class.getDeclaredField("yHeadRot");
        yaw.setAccessible(true);
        yaw.setByte(packet, (byte) 9);
        assertTrue(two.clientFrames(packet, out));
        assertEquals(9, out.get(1).getByte(out.get(1).writerIndex() - 1));
    }

    @Test
    void theFirstStateOfAnEntityStaysInLineWithItsSpawn() {
        Protocols.Table play = VanillaRuntime.protocols().table(Protocols.PLAY, Protocols.CLIENTBOUND);
        List<Class<?>> classes = Arrays.asList(play.classes);
        int spawn = classes.indexOf(ClientboundAddEntityPacket.class);
        int data = classes.indexOf(ClientboundSetEntityDataPacket.class);
        PacketInterest.wantAll();
        PacketLayer.Session session = new VanillaLayer().session(true);
        // Entity seven spawns and gets no values. Entity eight was there before.
        byte[][] frames = {{(byte) spawn, 7}, {(byte) data, 7, (byte) 255}, {(byte) data, 8, (byte) 255}};
        ByteBuf packed = Unpooled.buffer();
        for (byte[] frame : frames) {
            packed.writeIntLE(frame.length).writeBytes(frame);
        }
        Batch batch = session.forClient(Frames.of(ByteBufUtil.getBytes(packed)), true);
        assertEquals(List.of(false, false, true), List.of(batch.isWide(0), batch.isWide(1), batch.isWide(2)));
        ClientboundSetEntityDataPacket packet = (ClientboundSetEntityDataPacket) batch.packet(2);
        assertEquals(8, packet.id());
        // A plugin may add to the list of a record.
        packet.packedItems().add(new SynchedEntityData.DataValue<>(3, EntityDataSerializers.BOOLEAN, true));
        List<ByteBuf> out = new ArrayList<>();
        assertTrue(session.clientFrames(packet, out));
        assertTrue(out.get(0).readableBytes() > frames[2].length);
    }

    @Test
    void entitiesAndBlocksLeadToBukkit() throws ReflectiveOperationException {
        assertEquals(CraftEntity.class, Entity.class.getMethod("getBukkitEntity").getReturnType());
        assertEquals(CraftServer.class, Level.class.getMethod("getCraftServer").getReturnType());
        assertNotNull(ServerLevel.class.getMethod("addFreshEntity", Entity.class, SpawnReason.class));
        assertEquals(Material.class, BlockState.class.getMethod("getBukkitMaterial").getReturnType());
        assertEquals(CraftBlockData.class, BlockState.class.getMethod("asBlockData").getReturnType());
    }

    @Test
    void registriesOfTheServerLoadWhenAsked() {
        assertTrue(VanillaRuntime.registries().lookupOrThrow(Registries.FEATURE).size() > 0);
    }

    @Test
    void generatorSettingsLoadTheirDimensionsWhenAsked() {
        WorldOptions options = new WorldOptions(7, true, false);
        WorldDimensions loaded = new WorldGenSettings(options, null).dimensions();
        assertNotNull(loaded.overworld());
        assertSame(loaded, new WorldGenSettings(options, loaded).dimensions());
    }

    @Test
    void chunkSourcesRunTheTasksOfPlugins() throws ReflectiveOperationException {
        WorldLevel level = Players.allocate(WorldLevel.class);
        WorldLevel.set(Level.class, "dimension", level, Level.OVERWORLD);
        LiveChunks chunks = Players.allocate(LiveChunks.class);
        WorldLevel.set(ServerChunkCache.class, "lightEngine", chunks, Players.allocate(LiveChunks.Light.class));
        Field queue = ServerChunkCache.class.getDeclaredField("mainThreadProcessor");
        queue.setAccessible(true);
        queue.set(chunks, LiveChunks.queue(chunks, level));
        BlockableEventLoop<?> tasks = (BlockableEventLoop<?>) queue.get(chunks);
        AtomicInteger ran = new AtomicInteger();
        tasks.execute(ran::incrementAndGet);
        assertEquals(0, ran.get());
        assertTrue(chunks.pollTask());
        assertEquals(1, ran.get());
        assertFalse(chunks.pollTask());
        tasks.execute(ran::incrementAndGet);
        tasks.managedBlock(() -> ran.get() == 2);
        assertEquals(2, ran.get());
    }

    @Test
    void tagsSurviveTheNamelessForm() {
        CompoundTag tag = new CompoundTag();
        tag.putString("id", "minecraft:chest");
        tag.putInt("x", 4);
        assertEquals(tag, Tags.read(Tags.write(tag)));
        assertTrue(Tags.read(new byte[0]).isEmpty());
    }

    @Test
    void levelsHaveTheMembersToMakeAnother() throws ReflectiveOperationException {
        assertEquals(WorldGenSettings.class, ServerLevel.class.getField("worldGenSettings").getType());
        assertNotNull(Level.class.getMethod("paperConfig"));
        assertTrue(Arrays.stream(ServerLevel.class.getConstructors()).anyMatch(made ->
                made.getParameterCount() == 14
                        && made.getParameterTypes()[13] == PaperWorldLoader.LoadedWorldData.class));
        assertNotNull(SavedDataStorage.class.getField("cache"));
    }

    @Test
    void levelsKeepBlocksForPlugins() throws ReflectiveOperationException {
        assertEquals(boolean.class, Level.class.getField("captureBlockStates").getType());
        assertEquals(boolean.class, Level.class.getField("captureTreeGeneration").getType());
        assertEquals(Map.class, Level.class.getField("capturedBlockStates").getType());
    }

    @Test
    void menusHaveTheMembersPluginsUse() throws ReflectiveOperationException {
        assertNotNull(AbstractContainerMenu.class.getField("checkReachable"));
        assertNotNull(AbstractContainerMenu.class.getMethod("getBukkitView"));
        assertNotNull(AbstractContainerMenu.class.getMethod("getTitle"));
        assertEquals(CraftAnvilView.class, AnvilMenu.class.getDeclaredMethod("getBukkitView").getReturnType());
    }
}
