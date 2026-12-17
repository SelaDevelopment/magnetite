package dev.magnetite.bridge.registry;

import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.tag.Tag;
import io.papermc.paper.registry.tag.TagKey;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Comparator;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.stream.Stream;
import org.bukkit.Keyed;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.jspecify.annotations.Nullable;

/** Registry whose entries are keys paper-api names. */
final class KeyedRegistry<T extends Keyed> implements Registry<T> {

    /** Creates the entry for a key. */
    @FunctionalInterface
    interface Factory<T> {
        /** Creates an entry whose ordinal follows the API declaration order. */
        T create(NamespacedKey key, int ordinal);
    }

    private static final StackWalker WALKER = StackWalker.getInstance();

    private final RegistryKey<T> registryKey;
    private final List<String> holders;
    private final @Nullable Factory<T> factory;
    private final Map<NamespacedKey, T> entries = new ConcurrentHashMap<>();
    private final Map<NamespacedKey, RegistryTag<T>> tags = new ConcurrentHashMap<>();
    private final AtomicInteger ordinals = new AtomicInteger();
    private volatile boolean loaded;
    private boolean loading;

    /** Creates a registry filled on demand from the holder classes. */
    KeyedRegistry(RegistryKey<T> registryKey, List<String> holders, Factory<T> factory) {
        this.registryKey = registryKey;
        this.holders = List.copyOf(holders);
        this.factory = factory;
    }

    /** Creates a registry with a fixed set of entries. */
    KeyedRegistry(RegistryKey<T> registryKey, Collection<T> fixed) {
        this.registryKey = registryKey;
        this.holders = List.of();
        this.factory = null;
        for (T entry : fixed) {
            try {
                entries.put(entry.getKey(), entry);
            } catch (RuntimeException e) {
                // Entries without a key.
            }
        }
        this.loaded = true;
    }

    // Runs the static initializers of the holder classes and adds the entries that only data packs name.
    private void load() {
        if (loaded) {
            return;
        }
        synchronized (this) {
            if (!loaded && !loading) {
                loading = true;
                fill();
                loaded = true;
            }
        }
    }

    private void fill() {
        ClassLoader loader = KeyedRegistry.class.getClassLoader();
        for (String holder : holders) {
            try {
                Class.forName(holder, true, loader);
            } catch (ClassNotFoundException | LinkageError e) {
                // A holder that cannot load names nothing.
            }
        }
        Factory<T> make = factory;
        if (make != null) {
            for (NamespacedKey key : GameData.get().names(registryKey.key().asString())) {
                entries.computeIfAbsent(key, k -> make.create(k, ordinals.getAndIncrement()));
            }
        }
    }

    /** Adds the entries plugins brought with the next read. */
    void refresh() {
        synchronized (this) {
            loaded = loaded && factory == null;
            loading = false;
        }
    }

    private static boolean inApiInitializer() {
        return WALKER.walk(frames -> frames.anyMatch(f -> f.getMethodName().equals("<clinit>")
                && (f.getClassName().startsWith("org.bukkit.") || f.getClassName().startsWith("io.papermc.paper."))
                && !f.getClassName().startsWith("org.bukkit.craftbukkit.")));
    }

    @Override
    public @Nullable T get(NamespacedKey key) {
        T entry = entries.get(key);
        if (entry != null) {
            return entry;
        }
        Factory<T> make = factory;
        if (make != null && inApiInitializer()) {
            return entries.computeIfAbsent(key, k -> make.create(k, ordinals.getAndIncrement()));
        }
        load();
        return entries.get(key);
    }

    @Override
    public @Nullable NamespacedKey getKey(T value) {
        return value.getKey();
    }

    private Map<NamespacedKey, List<NamespacedKey>> tagData() {
        return GameData.get().tags(registryKey.key().asString());
    }

    @Override
    public boolean hasTag(TagKey<T> key) {
        NamespacedKey name = namespaced(key);
        return name != null && tagData().containsKey(name);
    }

    @Override
    public Tag<T> getTag(TagKey<T> key) {
        NamespacedKey name = namespaced(key);
        List<NamespacedKey> members = name == null ? null : tagData().get(name);
        if (name == null || members == null) {
            throw new NoSuchElementException("No tag " + key + " in " + registryKey);
        }
        RegistryTag<T> known = tags.get(name);
        if (known != null && known.holds(members)) {
            return known;
        }
        RegistryTag<T> made = new RegistryTag<>(registryKey, name, members);
        tags.put(name, made);
        return made;
    }

    @Override
    public Collection<Tag<T>> getTags() {
        List<Tag<T>> out = new ArrayList<>();
        for (Map.Entry<NamespacedKey, List<NamespacedKey>> tag : tagData().entrySet()) {
            out.add(new RegistryTag<>(registryKey, tag.getKey(), tag.getValue()));
        }
        return out;
    }

    private static @Nullable NamespacedKey namespaced(TagKey<?> key) {
        return NamespacedKey.fromString(key.key().asString());
    }

    private List<T> sorted() {
        load();
        List<T> out = new ArrayList<>(entries.values());
        out.sort(Comparator.comparing(e -> e.getKey().toString()));
        return out;
    }

    @Override
    public Iterator<T> iterator() {
        return sorted().iterator();
    }

    @Override
    public Stream<T> stream() {
        return sorted().stream();
    }

    @Override
    public Stream<NamespacedKey> keyStream() {
        return sorted().stream().map(Keyed::getKey);
    }

    @Override
    public int size() {
        load();
        return entries.size();
    }

    @Override
    public String toString() {
        return "KeyedRegistry{" + registryKey + "}";
    }
}
