package dev.magnetite.extractor;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.mojang.serialization.DynamicOps;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.net.URI;
import java.nio.file.FileSystem;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Base64;
import java.util.Comparator;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.stream.Stream;
import net.minecraft.SharedConstants;
import net.minecraft.WorldVersion;
import net.minecraft.core.RegistrySynchronization;
import net.minecraft.nbt.NbtOps;
import net.minecraft.nbt.Tag;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.syncher.EntityDataAccessor;
import net.minecraft.network.syncher.EntityDataSerializers;
import net.minecraft.server.RegistryLayer;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.metadata.pack.PackFormat;
import net.minecraft.server.packs.repository.KnownPack;
import net.minecraft.tags.TagNetworkSerialization;

/** Dumps vanilla version info, network registries, network tags and entity data accessors. */
public final class Extractor {
    private Extractor() {}

    /** Entry point. */
    public static void main(String[] args) throws Exception {
        if (args.length != 1) {
            System.err.println("usage: Extractor <output-dir>");
            System.exit(2);
        }
        Path out = Path.of(args[0]);
        Files.createDirectories(out);
        try (VanillaContext ctx = VanillaContext.load()) {
            writeVersion(out);
            writeRegistries(ctx, out);
            writeTags(ctx, out);
            writeEntityData(out);
            PhysicsExtractor.writeAll(out);
            LightExtractor.write(out);
            BlockDataExtractor.write(ctx, out);
            ItemComponentsExtractor.write(ctx, out);
            RedstoneExtractor.write(out);
            MapColorExtractor.write(out);
            PoiTypesExtractor.write(out);
            LootParamSetsExtractor.write(out);
            LegacyShapesExtractor.write(out);
            ApiFactsExtractor.write(out, ctx);
        }
        System.out.println("[magnetite] extractor done");
    }

    private static void writeVersion(Path out) throws Exception {
        WorldVersion v = SharedConstants.getCurrentVersion();
        JsonObject o = new JsonObject();
        o.addProperty("id", v.id());
        o.addProperty("name", v.name());
        o.addProperty("protocol_version", v.protocolVersion());
        o.addProperty("data_version", v.dataVersion().version());
        o.addProperty("known_pack_core_version", KnownPack.vanilla("core").version());
        PackFormat data = v.packVersion(PackType.SERVER_DATA);
        o.addProperty("data_pack_major", data.major());
        o.addProperty("data_pack_minor", data.minor());
        Json.write(out.resolve("version.json"), o);
    }

    static String nbtBase64(Tag tag) {
        ByteBuf buf = Unpooled.buffer();
        ByteBufCodecs.TAG.encode(buf, tag);
        byte[] bytes = new byte[buf.readableBytes()];
        buf.readBytes(bytes);
        return Base64.getEncoder().encodeToString(bytes);
    }

    private static void writeRegistries(VanillaContext ctx, Path out) throws Exception {
        var layered = ctx.registries();
        DynamicOps<Tag> ops = layered.compositeAccess().createSerializationContext(NbtOps.INSTANCE);
        var world = layered.getAccessFrom(RegistryLayer.WORLD);

        // Entries a client with the core pack can skip.
        Map<String, Set<String>> skippable = new LinkedHashMap<>();
        RegistrySynchronization.packRegistries(ops, world, Set.of(KnownPack.vanilla("core")), (key, entries) -> {
            Set<String> ids = new HashSet<>();
            entries.forEach(e -> {
                if (e.data().isEmpty()) {
                    ids.add(e.id().toString());
                }
            });
            skippable.put(key.identifier().toString(), ids);
        });

        JsonArray registries = new JsonArray();
        RegistrySynchronization.packRegistries(ops, world, Set.of(), (key, entries) -> {
            String registryId = key.identifier().toString();
            JsonObject reg = new JsonObject();
            reg.addProperty("registry", registryId);
            JsonArray list = new JsonArray();
            Set<String> skip = skippable.getOrDefault(registryId, Set.of());
            for (var e : entries) {
                JsonObject entry = new JsonObject();
                entry.addProperty("id", e.id().toString());
                entry.addProperty("known_pack_core", skip.contains(e.id().toString()));
                e.data().ifPresent(tag -> entry.addProperty("nbt", nbtBase64(tag)));
                list.add(entry);
            }
            reg.add("entries", list);
            registries.add(reg);
        });
        Json.write(out.resolve("network_registries.json"), registries);
    }

    private static void writeTags(VanillaContext ctx, Path out) throws Exception {
        var payloads = TagNetworkSerialization.serializeTagsToNetwork(ctx.registries());
        JsonObject root = new JsonObject();
        payloads.entrySet().stream()
                .sorted(Comparator.comparing(e -> e.getKey().identifier().toString()))
                .forEach(e -> {
                    JsonObject tags = new JsonObject();
                    new TreeMap<>(e.getValue().tags()).forEach((id, ints) -> {
                        JsonArray arr = new JsonArray();
                        ints.forEach(arr::add);
                        tags.add(id.toString(), arr);
                    });
                    root.add(e.getKey().identifier().toString(), tags);
                });
        Json.write(out.resolve("network_tags.json"), root);
    }

    /** Dumps synched data accessors of every entity class. */
    private static void writeEntityData(Path out) throws Exception {
        URI jar = SharedConstants.class.getProtectionDomain().getCodeSource().getLocation().toURI();
        List<String> classNames = new ArrayList<>();
        try (FileSystem fs = FileSystems.newFileSystem(Path.of(jar))) {
            Path root = fs.getPath("net/minecraft/world/entity");
            try (Stream<Path> walk = Files.walk(root)) {
                walk.map(Path::toString)
                        .filter(p -> p.endsWith(".class"))
                        .map(p -> p.startsWith("/") ? p.substring(1) : p)
                        .forEach(p -> classNames.add(p.substring(0, p.length() - 6).replace('/', '.')));
            }
        }
        classNames.sort(null);
        JsonObject root = new JsonObject();
        ClassLoader loader = Extractor.class.getClassLoader();
        for (String name : classNames) {
            Class<?> cls;
            try {
                cls = Class.forName(name, true, loader);
            } catch (Throwable t) {
                continue;
            }
            JsonObject fields = new JsonObject();
            for (Field f : cls.getDeclaredFields()) {
                if (!Modifier.isStatic(f.getModifiers()) || f.getType() != EntityDataAccessor.class) {
                    continue;
                }
                f.setAccessible(true);
                EntityDataAccessor<?> acc = (EntityDataAccessor<?>) f.get(null);
                JsonObject a = new JsonObject();
                a.addProperty("index", acc.id());
                a.addProperty("serializer", EntityDataSerializers.getSerializedId(acc.serializer()));
                fields.add(f.getName(), a);
            }
            if (fields.size() == 0) {
                continue;
            }
            JsonObject c = new JsonObject();
            c.addProperty("super", cls.getSuperclass() == null ? null : cls.getSuperclass().getName());
            c.add("accessors", fields);
            root.add(name, c);
        }
        Json.write(out.resolve("entity_data.json"), root);
    }
}
