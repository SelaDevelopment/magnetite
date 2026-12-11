package dev.magnetite.bridge.plugin;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.jar.JarFile;
import java.util.logging.Level;
import java.util.logging.Logger;
import java.util.zip.ZipEntry;
import org.bukkit.configuration.file.YamlConfiguration;
import org.bukkit.plugin.InvalidDescriptionException;
import org.bukkit.plugin.PluginDescriptionFile;
import org.jspecify.annotations.Nullable;

/** Reads plugin.yml or paper-plugin.yml from plugin jars and orders them by their dependencies. */
final class PluginScanner {

    /** A plugin jar that has a valid description. */
    record Candidate(File file, PluginDescriptionFile description, boolean folia, @Nullable PaperPluginMeta paper) {
        String name() {
            return description.getName();
        }

        // Dependencies that must exist, the hard ones plus Paper's required ones of any order.
        List<String> required() {
            if (paper == null) {
                return description.getDepend();
            }
            return paper.requiredServerDependencies();
        }
    }

    private final Logger logger;

    PluginScanner(Logger logger) {
        this.logger = logger;
    }

    /** Lists every jar of a folder in name order. */
    static File[] jars(File folder) {
        File[] files = folder.listFiles((dir, name) -> name.toLowerCase(Locale.ROOT).endsWith(".jar"));
        if (files == null) {
            return new File[0];
        }
        Arrays.sort(files, Comparator.comparing(File::getName));
        return files;
    }

    /** Lists the jars of the community adapters folder in name order. */
    static File[] adapterJars(File folder, Logger logger) {
        File[] entries = folder.listFiles();
        if (entries == null) {
            return new File[0];
        }
        List<File> jars = new ArrayList<>();
        for (File entry : entries) {
            if (entry.isFile() && entry.getName().toLowerCase(Locale.ROOT).endsWith(".jar")) {
                jars.add(entry);
            } else {
                logger.warning("Ignoring " + entry.getPath() + ", only adapter jars load from the adapters folder");
            }
        }
        jars.sort(Comparator.comparing(File::getName));
        return jars.toArray(new File[0]);
    }

    /** Reads descriptions, dropping unreadable jars and duplicate names. */
    List<Candidate> read(File[] files) {
        List<Candidate> out = new ArrayList<>();
        Map<String, Candidate> seen = new HashMap<>();
        for (File file : files) {
            Candidate candidate = read(file);
            if (candidate == null) {
                continue;
            }
            String key = candidate.name().toLowerCase(Locale.ROOT);
            Candidate previous = seen.putIfAbsent(key, candidate);
            if (previous != null) {
                logger.severe("Ambiguous plugin name " + candidate.name() + " for files " + previous.file().getPath()
                        + " and " + file.getPath() + ", keeping the first");
                continue;
            }
            out.add(candidate);
        }
        return out;
    }

    private @Nullable Candidate read(File file) {
        try (JarFile jar = new JarFile(file)) {
            // Like Paper, paper-plugin.yml wins when a jar has both.
            ZipEntry paperEntry = jar.getEntry("paper-plugin.yml");
            if (paperEntry != null) {
                byte[] bytes;
                try (InputStream in = jar.getInputStream(paperEntry)) {
                    bytes = in.readAllBytes();
                }
                PaperPluginMeta meta = PaperPluginMeta.parse(bytes);
                return new Candidate(file, meta.toDescription(), meta.folia(), meta);
            }
            ZipEntry entry = jar.getEntry("plugin.yml");
            if (entry == null) {
                logger.severe("Could not load " + file.getPath() + ", the jar has no plugin.yml or paper-plugin.yml");
                return null;
            }
            byte[] bytes;
            try (InputStream in = jar.getInputStream(entry)) {
                bytes = in.readAllBytes();
            }
            PluginDescriptionFile description = new PluginDescriptionFile(new ByteArrayInputStream(bytes));
            YamlConfiguration raw = YamlConfiguration.loadConfiguration(
                    new InputStreamReader(new ByteArrayInputStream(bytes), StandardCharsets.UTF_8));
            return new Candidate(file, description, raw.getBoolean("folia-supported", false), null);
        } catch (IOException | InvalidDescriptionException | RuntimeException e) {
            logger.log(Level.SEVERE, "Could not load " + file.getPath(), e);
            return null;
        }
    }

    /** Orders candidates so every plugin loads after its dependencies. */
    List<Candidate> order(List<Candidate> candidates, Set<String> available) {
        Map<String, Candidate> byName = new HashMap<>();
        for (Candidate c : candidates) {
            byName.putIfAbsent(c.name().toLowerCase(Locale.ROOT), c);
        }
        for (Candidate c : candidates) {
            for (String provided : c.description().getProvides()) {
                byName.putIfAbsent(provided.toLowerCase(Locale.ROOT), c);
            }
        }
        Map<Candidate, Set<Candidate>> hard = new HashMap<>();
        Map<Candidate, Set<Candidate>> soft = new HashMap<>();
        Map<Candidate, Set<Candidate>> needs = new HashMap<>();
        for (Candidate c : candidates) {
            hard.put(c, new LinkedHashSet<>());
            soft.put(c, new LinkedHashSet<>());
            needs.put(c, new LinkedHashSet<>());
        }
        Set<Candidate> failed = new HashSet<>();
        for (Candidate c : candidates) {
            List<String> missing = new ArrayList<>();
            for (String dep : c.description().getDepend()) {
                Candidate d = byName.get(dep.toLowerCase(Locale.ROOT));
                if (d != null && d != c) {
                    hard.get(c).add(d);
                }
            }
            for (String dep : c.required()) {
                String key = dep.toLowerCase(Locale.ROOT);
                Candidate d = byName.get(key);
                if (d == null && !available.contains(key)) {
                    missing.add(dep);
                } else if (d != null && d != c) {
                    needs.get(c).add(d);
                }
            }
            for (String dep : c.description().getSoftDepend()) {
                Candidate d = byName.get(dep.toLowerCase(Locale.ROOT));
                if (d != null && d != c) {
                    soft.get(c).add(d);
                }
            }
            for (String before : c.description().getLoadBefore()) {
                Candidate d = byName.get(before.toLowerCase(Locale.ROOT));
                if (d != null && d != c) {
                    soft.get(d).add(c);
                }
            }
            if (!missing.isEmpty()) {
                logger.severe("Could not load " + c.file().getPath() + ", unknown dependencies " + missing);
                failed.add(c);
            }
        }
        boolean changed = true;
        while (changed) {
            changed = false;
            for (Candidate c : candidates) {
                if (!failed.contains(c) && needs.get(c).stream().anyMatch(failed::contains)) {
                    logger.severe("Could not load " + c.file().getPath() + ", a dependency failed to load");
                    failed.add(c);
                    changed = true;
                }
            }
        }
        List<Candidate> remaining = new ArrayList<>();
        for (Candidate c : candidates) {
            if (!failed.contains(c)) {
                remaining.add(c);
            }
        }
        List<Candidate> ordered = new ArrayList<>();
        Set<Candidate> done = new HashSet<>();
        while (!remaining.isEmpty()) {
            Candidate next = null;
            for (Candidate c : remaining) {
                if (done.containsAll(hard.get(c)) && soft.get(c).stream().noneMatch(remaining::contains)) {
                    next = c;
                    break;
                }
            }
            if (next == null) {
                for (Candidate c : remaining) {
                    if (done.containsAll(hard.get(c))) {
                        next = c;
                        break;
                    }
                }
            }
            if (next == null) {
                for (Candidate c : remaining) {
                    logger.severe("Could not load " + c.file().getPath() + ", circular dependency");
                }
                break;
            }
            ordered.add(next);
            done.add(next);
            remaining.remove(next);
        }
        return ordered;
    }

    /** Orders the Paper plugins for the bootstrap phase by their bootstrap dependencies. */
    List<Candidate> bootstrapOrder(List<Candidate> candidates) {
        Map<String, Candidate> byName = new HashMap<>();
        for (Candidate c : candidates) {
            byName.putIfAbsent(c.name().toLowerCase(Locale.ROOT), c);
            for (String provided : c.description().getProvides()) {
                byName.putIfAbsent(provided.toLowerCase(Locale.ROOT), c);
            }
        }
        Map<Candidate, Set<Candidate>> before = new HashMap<>();
        Map<Candidate, Set<Candidate>> needs = new HashMap<>();
        for (Candidate c : candidates) {
            before.computeIfAbsent(c, k -> new LinkedHashSet<>());
            needs.put(c, new LinkedHashSet<>());
        }
        Set<Candidate> failed = new HashSet<>();
        for (Candidate c : candidates) {
            PaperPluginMeta meta = c.paper();
            if (meta == null) {
                continue;
            }
            List<String> missing = new ArrayList<>();
            for (Map.Entry<String, PaperPluginMeta.Dependency> e : meta.bootstrapDependencies().entrySet()) {
                Candidate d = byName.get(e.getKey().toLowerCase(Locale.ROOT));
                if (d == null) {
                    if (e.getValue().required()) {
                        missing.add(e.getKey());
                    }
                    continue;
                }
                if (d == c) {
                    continue;
                }
                if (e.getValue().required()) {
                    needs.get(c).add(d);
                }
                if (e.getValue().load() == PaperPluginMeta.LoadOrder.BEFORE) {
                    before.get(c).add(d);
                } else if (e.getValue().load() == PaperPluginMeta.LoadOrder.AFTER) {
                    before.get(d).add(c);
                }
            }
            if (!missing.isEmpty()) {
                logger.severe("Could not load " + c.file().getPath() + ", unknown bootstrap dependencies " + missing);
                failed.add(c);
            }
        }
        boolean changed = true;
        while (changed) {
            changed = false;
            for (Candidate c : candidates) {
                if (!failed.contains(c) && needs.get(c).stream().anyMatch(failed::contains)) {
                    logger.severe("Could not load " + c.file().getPath() + ", a bootstrap dependency failed to load");
                    failed.add(c);
                    changed = true;
                }
            }
        }
        List<Candidate> remaining = new ArrayList<>();
        for (Candidate c : candidates) {
            if (!failed.contains(c)) {
                remaining.add(c);
            }
        }
        List<Candidate> ordered = new ArrayList<>();
        while (!remaining.isEmpty()) {
            Candidate next = null;
            for (Candidate c : remaining) {
                if (before.get(c).stream().noneMatch(remaining::contains)) {
                    next = c;
                    break;
                }
            }
            if (next == null) {
                for (Candidate c : remaining) {
                    logger.severe("Could not load " + c.file().getPath() + ", circular bootstrap dependency");
                }
                break;
            }
            ordered.add(next);
            remaining.remove(next);
        }
        return ordered;
    }

    /** Returns the hard and soft dependencies of a candidate that are part of a load. */
    static Set<String> dependencyNames(Candidate c) {
        Set<String> names = new LinkedHashSet<>();
        for (String dep : c.description().getDepend()) {
            names.add(dep.toLowerCase(Locale.ROOT));
        }
        for (String dep : c.description().getSoftDepend()) {
            names.add(dep.toLowerCase(Locale.ROOT));
        }
        return names;
    }
}
