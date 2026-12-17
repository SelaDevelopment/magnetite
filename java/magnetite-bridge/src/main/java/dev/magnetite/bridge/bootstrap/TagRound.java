package dev.magnetite.bridge.bootstrap;

import dev.magnetite.bridge.bootstrap.BootstrapHost.Line;
import dev.magnetite.bridge.bootstrap.BootstrapHost.Members;
import dev.magnetite.bridge.lifecycle.EventType;
import dev.magnetite.bridge.lifecycle.Lifecycle;
import dev.magnetite.bridge.registry.GameData;
import dev.magnetite.bridge.registry.MagnetiteRegistryAccess;
import io.papermc.paper.plugin.bootstrap.BootstrapContext;
import io.papermc.paper.plugin.lifecycle.event.registrar.ReloadableRegistrarEvent.Cause;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import io.papermc.paper.tag.PostFlattenTagRegistrar;
import io.papermc.paper.tag.PreFlattenTagRegistrar;
import io.papermc.paper.tag.TagEntry;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.Set;
import java.util.logging.Logger;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** Fires the tag events of one registry and collects the tags plugins changed. */
public final class TagRound<T> {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");

    // The server holds tags of plugins.
    private static boolean filled;

    private final RegistryKey<T> registry;
    private final Map<String, List<TagEntry<T>>> raw = new LinkedHashMap<>();

    private TagRound(RegistryKey<T> registry) {
        this.registry = registry;
        BootstrapHost.tags(registry).forEach((tag, lines) -> raw.put(tag, entries(lines)));
    }

    /** Runs the tag events of every registry plugins listen to. */
    public static void runAll(Cause cause) {
        List<Members> changed = new ArrayList<>();
        for (RegistryKey<?> registry : MagnetiteRegistryAccess.keys()) {
            String name = registry.key().asString();
            EventType<?, ?, ?> before = Lifecycle.handled("tags_pre_flatten/" + name);
            EventType<?, ?, ?> after = Lifecycle.handled("tags_post_flatten/" + name);
            if (before != null || after != null) {
                changed.addAll(new TagRound<>(registry).run(before, after, cause));
            }
        }
        if (changed.isEmpty() && !filled) {
            return;
        }
        filled = !changed.isEmpty();
        BootstrapHost.setTags(changed);
        GameData.forgetTags();
    }

    private List<Members> run(@Nullable EventType<?, ?, ?> before, @Nullable EventType<?, ?, ?> after, Cause cause) {
        Map<String, Set<String>> old = flatten(false);
        if (before != null) {
            Lifecycle.fireRegistrar(before, new Raw(), BootstrapContext.class, cause, owner -> { });
        }
        Map<String, Set<String>> flat = flatten(before != null);
        if (after != null) {
            Lifecycle.fireRegistrar(after, new Flat(flat), BootstrapContext.class, cause, owner -> { });
        }
        Set<String> tags = new LinkedHashSet<>(flat.keySet());
        tags.addAll(old.keySet());
        List<Members> out = new ArrayList<>();
        for (String tag : tags) {
            Set<String> now = flat.getOrDefault(tag, Set.of());
            if (!now.equals(old.get(tag))) {
                out.add(new Members(registry, tag, now));
            }
        }
        return out;
    }

    private List<TagEntry<T>> entries(List<Line> lines) {
        List<TagEntry<T>> out = new ArrayList<>(lines.size());
        for (Line line : lines) {
            out.add(line.tag() ? TagEntry.tagEntry(TagKey.create(registry, line.id()), line.required())
                    : TagEntry.valueEntry(TypedKey.create(registry, line.id()), line.required()));
        }
        return out;
    }

    // Resolves nested tags. A tag that misses something it needs goes away.
    private Map<String, Set<String>> flatten(boolean report) {
        Set<String> known = new HashSet<>();
        for (NamespacedKey key : GameData.get().names(registry.key().asString())) {
            known.add(key.toString());
        }
        Map<String, Set<String>> done = new HashMap<>();
        Map<String, Set<String>> out = new LinkedHashMap<>();
        for (String tag : raw.keySet()) {
            Set<String> ids = resolve(tag, known, done, new HashSet<>(), report);
            if (ids != null) {
                out.put(tag, new LinkedHashSet<>(ids));
            }
        }
        return out;
    }

    private @Nullable Set<String> resolve(String tag, Set<String> known, Map<String, Set<String>> done,
            Set<String> open, boolean report) {
        if (done.containsKey(tag)) {
            return done.get(tag);
        }
        List<TagEntry<T>> lines = raw.get(tag);
        if (lines == null || !open.add(tag)) {
            return null;
        }
        Set<String> out = new LinkedHashSet<>();
        List<String> missing = new ArrayList<>();
        for (TagEntry<T> line : lines) {
            String id = line.key().asString();
            if (line.isTag()) {
                Set<String> nested = resolve(id, known, done, open, report);
                if (nested != null) {
                    out.addAll(nested);
                } else if (line.isRequired()) {
                    missing.add("#" + id);
                }
            } else if (known.isEmpty() || known.contains(id)) {
                out.add(id);
            } else if (line.isRequired()) {
                missing.add(id);
            }
        }
        open.remove(tag);
        if (missing.isEmpty()) {
            done.put(tag, out);
            return out;
        }
        if (report) {
            LOGGER.warning("Couldn't load tag " + tag + " as it is missing following references: "
                    + String.join(", ", missing));
        }
        done.put(tag, null);
        return null;
    }

    private static NoSuchElementException absent(String tag) {
        return new NoSuchElementException("Tag " + tag + " is not present");
    }

    /** The tags as the data packs write them. */
    private final class Raw implements PreFlattenTagRegistrar<T> {

        @Override
        public RegistryKey<T> registryKey() {
            return registry;
        }

        @Override
        public Map<TagKey<T>, Collection<TagEntry<T>>> getAllTags() {
            Map<TagKey<T>, Collection<TagEntry<T>>> out = new LinkedHashMap<>();
            raw.forEach((tag, lines) -> out.put(TagKey.create(registry, tag), List.copyOf(lines)));
            return Collections.unmodifiableMap(out);
        }

        @Override
        public boolean hasTag(TagKey<T> tagKey) {
            return raw.containsKey(tagKey.key().asString());
        }

        @Override
        public List<TagEntry<T>> getTag(TagKey<T> tagKey) {
            List<TagEntry<T>> lines = raw.get(tagKey.key().asString());
            if (lines == null) {
                throw absent(tagKey.key().asString());
            }
            return List.copyOf(lines);
        }

        @Override
        public void addToTag(TagKey<T> tagKey, Collection<TagEntry<T>> entries) {
            raw.computeIfAbsent(tagKey.key().asString(), tag -> new ArrayList<>()).addAll(List.copyOf(entries));
        }

        @Override
        public void setTag(TagKey<T> tagKey, Collection<TagEntry<T>> entries) {
            raw.put(tagKey.key().asString(), new ArrayList<>(List.copyOf(entries)));
        }
    }

    /** The tags with their nested tags resolved. */
    private final class Flat implements PostFlattenTagRegistrar<T> {

        private final Map<String, Set<String>> tags;

        Flat(Map<String, Set<String>> tags) {
            this.tags = tags;
        }

        private List<TypedKey<T>> keys(Set<String> ids) {
            return ids.stream().map(id -> TypedKey.create(registry, id)).toList();
        }

        private List<String> ids(Collection<TypedKey<T>> values) {
            return values.stream().map(value -> value.key().asString()).toList();
        }

        @Override
        public RegistryKey<T> registryKey() {
            return registry;
        }

        @Override
        public Map<TagKey<T>, Collection<TypedKey<T>>> getAllTags() {
            Map<TagKey<T>, Collection<TypedKey<T>>> out = new LinkedHashMap<>();
            tags.forEach((tag, ids) -> out.put(TagKey.create(registry, tag), keys(ids)));
            return Collections.unmodifiableMap(out);
        }

        @Override
        public boolean hasTag(TagKey<T> tagKey) {
            return tags.containsKey(tagKey.key().asString());
        }

        @Override
        public Collection<TypedKey<T>> getTag(TagKey<T> tagKey) {
            Set<String> ids = tags.get(tagKey.key().asString());
            if (ids == null) {
                throw absent(tagKey.key().asString());
            }
            return keys(ids);
        }

        @Override
        public void addToTag(TagKey<T> tagKey, Collection<TypedKey<T>> values) {
            tags.computeIfAbsent(tagKey.key().asString(), tag -> new LinkedHashSet<>()).addAll(ids(values));
        }

        @Override
        public void setTag(TagKey<T> tagKey, Collection<TypedKey<T>> values) {
            tags.put(tagKey.key().asString(), new LinkedHashSet<>(ids(values)));
        }
    }
}
