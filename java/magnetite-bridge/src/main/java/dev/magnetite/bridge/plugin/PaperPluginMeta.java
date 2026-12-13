package dev.magnetite.bridge.plugin;

import io.papermc.paper.plugin.configuration.PluginMeta;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.regex.Pattern;
import org.bukkit.configuration.ConfigurationSection;
import org.bukkit.configuration.InvalidConfigurationException;
import org.bukkit.configuration.file.YamlConfiguration;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionDefault;
import org.bukkit.plugin.InvalidDescriptionException;
import org.bukkit.plugin.PluginDescriptionFile;
import org.bukkit.plugin.PluginLoadOrder;
import org.jspecify.annotations.Nullable;

/** A parsed paper-plugin.yml, with Paper's keys, defaults and dependency rules. */
public final class PaperPluginMeta implements PluginMeta {

    private static final Pattern NAME = Pattern.compile("^[A-Za-z0-9_.-]+$");
    private static final char SEPARATOR = (char) 1;

    /** When a dependency loads relative to the plugin. */
    public enum LoadOrder {
        /** The dependency loads first. */
        BEFORE,
        /** The dependency loads after the plugin. */
        AFTER,
        /** No ordering. */
        OMIT
    }

    /** One entry under dependencies. */
    public record Dependency(LoadOrder load, boolean required, boolean joinClasspath) {
    }

    private final String name;
    private final String main;
    private final @Nullable String bootstrapper;
    private final @Nullable String loader;
    private final String version;
    private final @Nullable String description;
    private final List<String> authors;
    private final List<String> contributors;
    private final @Nullable String website;
    private final @Nullable String prefix;
    private final PluginLoadOrder load;
    private final List<String> provides;
    private final boolean openClassloader;
    private final boolean folia;
    private final String apiVersion;
    private final PermissionDefault defaultPermission;
    private final List<Permission> permissions;
    private final Map<String, Dependency> bootstrapDependencies;
    private final Map<String, Dependency> serverDependencies;

    private PaperPluginMeta(YamlConfiguration yaml) throws InvalidDescriptionException {
        this.name = required(yaml, "name");
        if (!NAME.matcher(name).matches()) {
            throw new InvalidDescriptionException("name '" + name + "' contains invalid characters");
        }
        this.main = mainClass(yaml, "main", true);
        this.bootstrapper = yaml.isSet("bootstrapper") ? mainClass(yaml, "bootstrapper", false) : null;
        this.loader = yaml.isSet("loader") ? mainClass(yaml, "loader", false) : null;
        this.version = required(yaml, "version");
        this.apiVersion = required(yaml, "api-version");
        this.description = yaml.getString("description");
        this.authors = List.copyOf(yaml.getStringList("authors"));
        this.contributors = List.copyOf(yaml.getStringList("contributors"));
        this.website = yaml.getString("website");
        this.prefix = yaml.getString("prefix");
        String order = yaml.getString("load", "POSTWORLD").toUpperCase(Locale.ROOT);
        try {
            this.load = PluginLoadOrder.valueOf(order);
        } catch (IllegalArgumentException e) {
            throw new InvalidDescriptionException("load is not a valid choice, " + order);
        }
        this.provides = List.copyOf(yaml.getStringList("provides"));
        this.openClassloader = yaml.getBoolean("has-open-classloader", false);
        this.folia = yaml.getBoolean("folia-supported", false);
        String perm = yaml.getString("defaultPerm", yaml.getString("default-perm"));
        PermissionDefault def = perm == null ? PermissionDefault.OP : PermissionDefault.getByName(perm);
        if (def == null) {
            throw new InvalidDescriptionException("defaultPerm is not a valid choice, " + perm);
        }
        this.defaultPermission = def;
        ConfigurationSection perms = yaml.getConfigurationSection("permissions");
        try {
            this.permissions = perms == null ? List.of() : List.copyOf(Permission.loadPermissions(
                    toMap(perms), "Permission node '%s' in plugin description file is invalid", def));
        } catch (IllegalArgumentException e) {
            throw new InvalidDescriptionException(e, "permissions are invalid");
        }
        this.bootstrapDependencies = dependencies(yaml, "bootstrap");
        this.serverDependencies = dependencies(yaml, "server");
    }

    /** Parses paper-plugin.yml bytes. */
    public static PaperPluginMeta parse(byte[] bytes) throws InvalidDescriptionException {
        YamlConfiguration yaml = new YamlConfiguration();
        // Permission and plugin names hold dots, so paths split on a character no key uses.
        yaml.options().pathSeparator(SEPARATOR);
        try {
            yaml.loadFromString(new String(bytes, StandardCharsets.UTF_8));
        } catch (InvalidConfigurationException e) {
            throw new InvalidDescriptionException(e, "paper-plugin.yml is not valid YAML");
        }
        return new PaperPluginMeta(yaml);
    }

    private static String required(YamlConfiguration yaml, String key) throws InvalidDescriptionException {
        Object value = yaml.get(key);
        if (value == null || value instanceof ConfigurationSection) {
            throw new InvalidDescriptionException(key + " is required in paper-plugin.yml");
        }
        return value.toString();
    }

    private static String mainClass(YamlConfiguration yaml, String key, boolean required)
            throws InvalidDescriptionException {
        String value = required ? required(yaml, key) : String.valueOf(yaml.get(key));
        if (value.startsWith("org.bukkit.") || value.startsWith("io.papermc.paper.")) {
            throw new InvalidDescriptionException(key + " may not be within the org.bukkit or io.papermc.paper packages");
        }
        return value;
    }

    private static Map<String, Object> toMap(ConfigurationSection section) {
        Map<String, Object> out = new LinkedHashMap<>();
        for (String key : section.getKeys(false)) {
            Object value = section.get(key);
            out.put(key, value instanceof ConfigurationSection child ? toMap(child) : value);
        }
        return out;
    }

    private static Map<String, Dependency> dependencies(YamlConfiguration yaml, String phase)
            throws InvalidDescriptionException {
        ConfigurationSection all = yaml.getConfigurationSection("dependencies");
        ConfigurationSection section = all == null ? null : all.getConfigurationSection(phase);
        Map<String, Dependency> out = new LinkedHashMap<>();
        if (section == null) {
            return out;
        }
        for (String plugin : section.getKeys(false)) {
            ConfigurationSection entry = section.getConfigurationSection(plugin);
            String order = entry == null ? "OMIT" : entry.getString("load", "OMIT").toUpperCase(Locale.ROOT);
            LoadOrder load;
            try {
                load = LoadOrder.valueOf(order);
            } catch (IllegalArgumentException e) {
                throw new InvalidDescriptionException("dependencies." + phase + "." + plugin + ".load is invalid, " + order);
            }
            boolean required = entry == null || entry.getBoolean("required", true);
            boolean join = entry == null || entry.getBoolean("join-classpath", true);
            out.put(plugin, new Dependency(load, required, join));
        }
        return out;
    }

    /** Builds the PluginDescriptionFile Paper hands to the plugin, without YAML commands. */
    PluginDescriptionFile toDescription() {
        return new PluginDescriptionFile(name, name, provides, main, "", getPluginDependencies(),
                getPluginSoftDependencies(), getLoadBeforePlugins(), version, Map.of(), description, authors,
                contributors, website, prefix, load, permissions, defaultPermission, Set.of(), apiVersion,
                List.of());
    }

    /** Returns the bootstrapper class name. */
    public @Nullable String bootstrapper() {
        return bootstrapper;
    }

    /** Returns the loader class name. */
    public @Nullable String loader() {
        return loader;
    }

    /** Tells whether every plugin may see this plugin's classes and it sees theirs. */
    public boolean openClassloader() {
        return openClassloader;
    }

    /** Tells whether the plugin declared folia-supported. */
    public boolean folia() {
        return folia;
    }

    /** Returns the dependencies of the bootstrapper, keyed by plugin name. */
    public Map<String, Dependency> bootstrapDependencies() {
        return bootstrapDependencies;
    }

    /** Returns the dependencies of the plugin itself, keyed by plugin name. */
    public Map<String, Dependency> serverDependencies() {
        return serverDependencies;
    }

    private List<String> server(boolean required, LoadOrder order) {
        List<String> out = new ArrayList<>();
        for (Map.Entry<String, Dependency> e : serverDependencies.entrySet()) {
            if (e.getValue().required() == required && e.getValue().load() == order) {
                out.add(e.getKey());
            }
        }
        return List.copyOf(out);
    }

    /** Lists every required server dependency, whatever its load order. */
    public List<String> requiredServerDependencies() {
        List<String> out = new ArrayList<>();
        for (Map.Entry<String, Dependency> e : serverDependencies.entrySet()) {
            if (e.getValue().required()) {
                out.add(e.getKey());
            }
        }
        return out;
    }

    /** Lists the plugins whose classes this one may load, from both dependency phases. */
    public List<String> classpathDependencies() {
        List<String> out = new ArrayList<>();
        for (Map<String, Dependency> deps : List.of(serverDependencies, bootstrapDependencies)) {
            for (Map.Entry<String, Dependency> e : deps.entrySet()) {
                if (e.getValue().joinClasspath() && !out.contains(e.getKey())) {
                    out.add(e.getKey());
                }
            }
        }
        return out;
    }

    @Override
    public String getName() {
        return name;
    }

    @Override
    public String getMainClass() {
        return main;
    }

    @Override
    public PluginLoadOrder getLoadOrder() {
        return load;
    }

    @Override
    public String getVersion() {
        return version;
    }

    @Override
    public @Nullable String getLoggerPrefix() {
        return prefix;
    }

    @Override
    public List<String> getPluginDependencies() {
        return server(true, LoadOrder.BEFORE);
    }

    @Override
    public List<String> getPluginSoftDependencies() {
        return server(false, LoadOrder.BEFORE);
    }

    @Override
    public List<String> getLoadBeforePlugins() {
        List<String> out = new ArrayList<>(server(true, LoadOrder.AFTER));
        out.addAll(server(false, LoadOrder.AFTER));
        return List.copyOf(out);
    }

    @Override
    public List<String> getProvidedPlugins() {
        return provides;
    }

    @Override
    public List<String> getAuthors() {
        return authors;
    }

    @Override
    public List<String> getContributors() {
        return contributors;
    }

    @Override
    public @Nullable String getDescription() {
        return description;
    }

    @Override
    public @Nullable String getWebsite() {
        return website;
    }

    @Override
    public List<Permission> getPermissions() {
        return permissions;
    }

    @Override
    public PermissionDefault getPermissionDefault() {
        return defaultPermission;
    }

    @Override
    public String getAPIVersion() {
        return apiVersion;
    }

    @Override
    public String toString() {
        return "PaperPluginMeta{" + getDisplayName() + "}";
    }
}
