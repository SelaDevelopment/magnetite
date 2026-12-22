package dev.magnetite.bridge.bootstrap;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParseException;
import com.google.gson.JsonParser;
import dev.magnetite.bridge.bootstrap.BootstrapHost.PackFiles;
import dev.magnetite.bridge.lifecycle.Lifecycle;
import io.papermc.paper.datapack.Datapack;
import io.papermc.paper.datapack.DatapackManager;
import io.papermc.paper.datapack.DatapackRegistrar;
import io.papermc.paper.datapack.DatapackSource;
import io.papermc.paper.datapack.DiscoveredDatapack;
import io.papermc.paper.plugin.bootstrap.BootstrapContext;
import io.papermc.paper.plugin.configuration.PluginMeta;
import io.papermc.paper.plugin.lifecycle.event.registrar.ReloadableRegistrarEvent.Cause;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEvents;
import java.io.IOException;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.nio.file.FileSystem;
import java.nio.file.FileSystemNotFoundException;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Collections;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.Set;
import java.util.TreeMap;
import java.util.function.Consumer;
import java.util.logging.Logger;
import java.util.stream.Stream;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.serializer.gson.GsonComponentSerializer;
import org.bukkit.FeatureFlag;
import org.jspecify.annotations.Nullable;

/** Lets bootstrappers add data packs and take packs out. */
public final class PackDiscovery implements DatapackRegistrar {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static final Datapack.Compatibility[] COMPATIBILITY = Datapack.Compatibility.values();
    private static final String META = "pack.mcmeta";

    // The server holds packs of plugins or leaves packs out for them.
    private static boolean used;

    private final Map<String, DiscoveredDatapack> packs = new TreeMap<>();
    private @Nullable BootstrapContext context;
    private boolean changed;

    private PackDiscovery(DatapackManager manager) {
        for (Datapack pack : manager.getPacks()) {
            packs.put(pack.getName(), pack);
        }
    }

    /** Fires the discovery event. The first packs also bring entries for the registries. */
    public static void run(DatapackManager manager, Cause cause) {
        if (!Lifecycle.hasHandlers(LifecycleEvents.DATAPACK_DISCOVERY) && !used) {
            return;
        }
        if (used) {
            BootstrapHost.clearPacks();
            manager.refreshPacks();
        }
        PackDiscovery registrar = new PackDiscovery(manager);
        Lifecycle.fireRegistrar(LifecycleEvents.DATAPACK_DISCOVERY, registrar, BootstrapContext.class, cause,
                owner -> registrar.context = owner instanceof BootstrapContext now ? now : null);
        used = registrar.changed;
        if (used && cause == Cause.INITIAL) {
            BootstrapHost.usePacks();
        }
    }

    /** A pack a plugin brought. */
    private record Discovered(String getName, Component getTitle, Component getDescription, boolean isRequired,
            Datapack.Compatibility getCompatibility, Set<FeatureFlag> getRequiredFeatures,
            DatapackSource getSource) implements DiscoveredDatapack {
    }

    /** What a plugin says about its pack. */
    private static final class Options implements Configurer {

        private Component title;
        private boolean required;
        private boolean first;

        Options(String id) {
            this.title = Component.text(id);
        }

        @Override
        public Configurer title(Component title) {
            this.title = title;
            return this;
        }

        @Override
        public Configurer autoEnableOnServerStart(boolean autoEnableOnServerStart) {
            this.required = autoEnableOnServerStart;
            return this;
        }

        @Override
        public Configurer position(boolean fixed, Datapack.Position position) {
            this.first = position == Datapack.Position.BOTTOM;
            return this;
        }
    }

    @Override
    public boolean hasPackDiscovered(String name) {
        return packs.containsKey(name);
    }

    @Override
    public DiscoveredDatapack getDiscoveredPack(String name) {
        DiscoveredDatapack pack = packs.get(name);
        if (pack == null) {
            throw new NoSuchElementException("No pack with id " + name + " was discovered");
        }
        return pack;
    }

    @Override
    public boolean removeDiscoveredPack(String name) {
        if (packs.remove(name) == null) {
            return false;
        }
        BootstrapHost.removePack(name);
        changed = true;
        return true;
    }

    @Override
    public Map<String, DiscoveredDatapack> getDiscoveredPacks() {
        return Collections.unmodifiableMap(new TreeMap<>(packs));
    }

    private PluginMeta owner() {
        BootstrapContext now = context;
        if (now == null) {
            throw new IllegalStateException("Discovering packs is not supported outside of lifecycle events");
        }
        return now.getPluginMeta();
    }

    @Override
    public @Nullable DiscoveredDatapack discoverPack(URI uri, String id, Consumer<Configurer> configurer)
            throws IOException {
        return discoverPack(owner(), uri, id, configurer);
    }

    @Override
    public @Nullable DiscoveredDatapack discoverPack(Path path, String id, Consumer<Configurer> configurer)
            throws IOException {
        return discoverPack(owner(), path, id, configurer);
    }

    @Override
    public @Nullable DiscoveredDatapack discoverPack(PluginMeta plugin, URI uri, String id,
            Consumer<Configurer> configurer) throws IOException {
        try {
            return discoverPack(plugin, Path.of(uri), id, configurer);
        } catch (FileSystemNotFoundException e) {
            // A path inside a jar needs its jar open.
            try (FileSystem jar = FileSystems.newFileSystem(uri, Map.of())) {
                return discoverPack(plugin, jar.provider().getPath(uri), id, configurer);
            }
        }
    }

    @Override
    public @Nullable DiscoveredDatapack discoverPack(PluginMeta plugin, Path path, String id,
            Consumer<Configurer> configurer) throws IOException {
        owner();
        Options options = new Options(id);
        configurer.accept(options);
        if (Files.isRegularFile(path) && path.toString().endsWith(".zip")) {
            try (FileSystem zip = FileSystems.newFileSystem(path)) {
                return add(plugin, zip.getPath("/"), id, options, path);
            }
        }
        return add(plugin, path, id, options, path);
    }

    private @Nullable DiscoveredDatapack add(PluginMeta plugin, Path root, String id, Options options, Path shown)
            throws IOException {
        Path metaFile = root.resolve(META);
        if (!Files.isRegularFile(metaFile)) {
            LOGGER.info("Found non-pack entry '" + shown + "', ignoring");
            return null;
        }
        byte[] meta = Files.readAllBytes(metaFile);
        JsonObject about = about(meta, shown);
        if (about == null) {
            return null;
        }
        String name = plugin.getName() + "/" + id;
        String title = GsonComponentSerializer.gson().serialize(options.title);
        int compatibility = BootstrapHost.addPack(new PackFiles(name, title, options.required, options.first, meta,
                files(root.resolve("data"))));
        JsonElement text = about.getAsJsonObject("pack").get("description");
        Component description = text == null ? Component.empty()
                : GsonComponentSerializer.gson().deserializeFromTree(text);
        DiscoveredDatapack pack = new Discovered(name, options.title, description, options.required,
                COMPATIBILITY[compatibility], features(about), DatapackSource.PLUGIN);
        packs.put(name, pack);
        changed = true;
        return pack;
    }

    private static @Nullable JsonObject about(byte[] meta, Path shown) {
        try {
            JsonElement read = JsonParser.parseString(new String(meta, StandardCharsets.UTF_8));
            if (read instanceof JsonObject about && about.get("pack") instanceof JsonObject) {
                return about;
            }
        } catch (JsonParseException e) {
            // A file that is no JSON describes no pack.
        }
        LOGGER.warning("The pack.mcmeta of " + shown + " describes no pack");
        return null;
    }

    private static Map<String, byte[]> files(Path data) throws IOException {
        Map<String, byte[]> out = new TreeMap<>();
        if (!Files.isDirectory(data)) {
            return out;
        }
        List<Path> found;
        try (Stream<Path> walk = Files.walk(data)) {
            found = walk.filter(Files::isRegularFile).toList();
        }
        for (Path file : found) {
            String path = data.relativize(file).toString().replace('\\', '/');
            if (path.endsWith(".json") || path.endsWith(".mcfunction") || path.endsWith(".nbt")) {
                out.put(path, Files.readAllBytes(file));
            }
        }
        return out;
    }

    private static Set<FeatureFlag> features(JsonObject about) {
        Set<FeatureFlag> out = new LinkedHashSet<>();
        if (about.get("features") instanceof JsonObject features
                && features.get("enabled") instanceof JsonArray enabled) {
            for (JsonElement name : enabled) {
                FeatureFlag flag = FeatureFlag.ALL_FLAGS.value(Key.key(name.getAsString()));
                if (flag != null) {
                    out.add(flag);
                }
            }
        }
        return Collections.unmodifiableSet(out);
    }
}
