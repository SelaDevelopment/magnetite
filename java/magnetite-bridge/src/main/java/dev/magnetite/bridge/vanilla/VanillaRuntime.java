package dev.magnetite.bridge.vanilla;

import com.mojang.brigadier.exceptions.BuiltInExceptionProvider;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.net.PacketLayer;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import io.netty.util.ResourceLeakDetector;
import java.io.File;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import net.minecraft.SharedConstants;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.LayeredRegistryAccess;
import net.minecraft.core.Registry;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.RegistrySynchronization;
import net.minecraft.core.component.DataComponentInitializers;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.common.ClientboundUpdateTagsPacket;
import net.minecraft.network.protocol.configuration.ClientboundRegistryDataPacket;
import net.minecraft.network.protocol.configuration.ConfigurationProtocols;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.resources.ResourceProvider;
import net.minecraft.tags.TagLoader;
import net.minecraft.tags.TagNetworkSerialization;
import org.jspecify.annotations.Nullable;

/** Starts Mojang server classes and keeps the registries clients get. */
public final class VanillaRuntime {

    /** The host call that returns the registry generation and. */
    public static final int REGISTRY_DATA = 162;
    /** A file of registry frames tests use instead of Rust. */
    public static final String TEST_PAYLOADS = "magnetite.test.registry-payloads";

    private enum Layer { STATIC, REMOTE }

    /** Registry frames and the generation they belong to. */
    private record Payloads(long generation, List<byte[]> frames) {
    }

    private static final Object LOCK = new Object();
    private static volatile @Nullable Protocols protocols;
    private static volatile long generation = Long.MIN_VALUE;

    private VanillaRuntime() {
    }

    /** Starts the Minecraft classes for these plugin jars and builds the registries. Server thread only. */
    public static PacketLayer start(Collection<File> jars) {
        patch(jars);
        PrintStream out = System.out;
        PrintStream err = System.err;
        BuiltInExceptionProvider brigadier = CommandSyntaxException.BUILT_IN_EXCEPTIONS;
        ResourceLeakDetector.Level leaks = ResourceLeakDetector.getLevel();
        try {
            // The check builds every data upgrade and only writes log lines.
            SharedConstants.CHECK_DATA_FIXER_SCHEMA = false;
            SharedConstants.tryDetectVersion();
            Bootstrap.bootStrap();
        } finally {
            // Minecraft sets these for the whole JVM.
            System.setOut(out);
            System.setErr(err);
            CommandSyntaxException.BUILT_IN_EXCEPTIONS = brigadier;
            ResourceLeakDetector.setLevel(leaks);
        }
        synchronized (LOCK) {
            Payloads payloads = payloads(true);
            protocols = new Protocols(build(payloads.frames()));
            generation = payloads.generation();
        }
        return new VanillaLayer();
    }

    // Changes the classes or takes over the changes an earlier start made for the same plugins.
    private static void patch(Collection<File> jars) {
        ClassPatch patch = new ClassPatch();
        PatchedJar.Content earlier = PatchedJar.read();
        Map<String, Set<OwnMethod>> guarded;
        if (earlier != null) {
            patch.accept(earlier.types());
            guarded = earlier.guarded();
        } else {
            WorldField.add(patch);
            BukkitMembers.add(patch);
            ServerMembers.add(patch);
            PacketMembers.add(patch);
            MenuMembers.add(patch);
            CommandMembers.add(patch);
            PlayerMembers.add(patch);
            BlockCaches.add(patch);
            MemberTable.add(patch);
            guarded = PluginAccess.open(patch, jars);
            patch.define();
            PatchedJar.save(patch.made(), guarded);
        }
        OwnEntities.check(patch, guarded);
        WorldField.check(patch);
    }

    /** Rebuilds the registries when Rust changed them. */
    public static void refresh() {
        if (protocols == null || payloads(false).generation() == generation) {
            return;
        }
        synchronized (LOCK) {
            Payloads payloads = payloads(true);
            protocols = new Protocols(build(payloads.frames()));
            generation = payloads.generation();
        }
    }

    /** Returns the registries clients get. */
    public static RegistryAccess.Frozen registries() {
        return protocols().access;
    }

    static Protocols protocols() {
        Protocols p = protocols;
        if (p == null) {
            throw new IllegalStateException("The Minecraft classes have not started");
        }
        return p;
    }

    private static Payloads payloads(boolean frames) {
        String file = System.getProperty(TEST_PAYLOADS);
        if (file != null) {
            return fromFile(Path.of(file));
        }
        HostCall.Result r = HostCall.call(REGISTRY_DATA, 0, new Wire.Writer().i32(frames ? 1 : 0).toBytes());
        if (!r.ok()) {
            throw new IllegalStateException("Rust gave no registry data, code " + r.code());
        }
        Wire.Reader in = r.reader();
        long gen = in.i64();
        List<byte[]> list = new ArrayList<>();
        if (frames) {
            for (int n = in.i32(); n > 0; n--) {
                list.add(in.bytes());
            }
        }
        return new Payloads(gen, list);
    }

    private static Payloads fromFile(Path file) {
        try {
            ByteBuffer in = ByteBuffer.wrap(Files.readAllBytes(file)).order(ByteOrder.LITTLE_ENDIAN);
            List<byte[]> list = new ArrayList<>();
            while (in.hasRemaining()) {
                byte[] frame = new byte[in.getInt()];
                in.get(frame);
                list.add(frame);
            }
            return new Payloads(0, list);
        } catch (IOException e) {
            throw new IllegalStateException("Cannot read " + file, e);
        }
    }

    // Builds registries the way a client does from the configuration packets.
    @SuppressWarnings({"unchecked", "rawtypes"})
    private static RegistryAccess.Frozen build(List<byte[]> frames) {
        StreamCodec<ByteBuf, Packet<?>> config = (StreamCodec) ConfigurationProtocols.CLIENTBOUND.codec();
        Map<ResourceKey<? extends Registry<?>>, List<RegistrySynchronization.PackedRegistryEntry>> entries = new HashMap<>();
        Map<ResourceKey<? extends Registry<?>>, TagNetworkSerialization.NetworkPayload> tags = Map.of();
        for (byte[] frame : frames) {
            ByteBuf buf = Unpooled.wrappedBuffer(frame);
            Packet<?> p = config.decode(buf);
            if (p instanceof ClientboundRegistryDataPacket r) {
                entries.put(r.registry(), r.entries());
            } else if (p instanceof ClientboundUpdateTagsPacket t) {
                tags = t.tags();
            }
        }
        RegistryAccess.Frozen statics = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        List<Registry.PendingTags<?>> pending = new ArrayList<>();
        for (var t : tags.entrySet()) {
            TagNetworkSerialization.NetworkPayload payload = t.getValue();
            statics.lookup((ResourceKey) t.getKey()).ifPresent(reg -> {
                Registry registry = (Registry) reg;
                pending.add(registry.prepareTagReload(payload.resolve(registry)));
            });
        }
        List<HolderLookup.RegistryLookup<?>> context = TagLoader.buildUpdatedLookups(statics, pending);
        TagNetworkSerialization.NetworkPayload none = new TagNetworkSerialization.NetworkPayload(Map.of());
        Map<ResourceKey<? extends Registry<?>>, RegistryDataLoader.NetworkedRegistryData> networked = new HashMap<>();
        for (var e : entries.entrySet()) {
            networked.put(e.getKey(), new RegistryDataLoader.NetworkedRegistryData(e.getValue(), tags.getOrDefault(e.getKey(), none)));
        }
        RegistryAccess.Frozen remote = RegistryDataLoader.load(networked, ResourceProvider.EMPTY, context,
                RegistryDataLoader.SYNCHRONIZED_REGISTRIES, Runnable::run).join();
        pending.forEach(Registry.PendingTags::apply);
        RegistryAccess.Frozen full = new LayeredRegistryAccess<>(List.of(Layer.STATIC, Layer.REMOTE))
                .replaceFrom(Layer.STATIC, statics, remote).compositeAccess();
        BuiltInRegistries.DATA_COMPONENT_INITIALIZERS.build(full).forEach(DataComponentInitializers.PendingComponents::apply);
        return new LazyRegistries(full);
    }
}
