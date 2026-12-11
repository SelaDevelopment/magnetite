package dev.magnetite.bridge.server;

import com.google.common.collect.Collections2;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.base.AbstractHelpMap;
import dev.magnetite.bridge.command.VanillaCommands;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import java.io.File;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.function.Predicate;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.bukkit.ChatColor;
import org.bukkit.command.Command;
import org.bukkit.command.CommandExecutor;
import org.bukkit.command.CommandMap;
import org.bukkit.command.CommandSender;
import org.bukkit.command.ConsoleCommandSender;
import org.bukkit.command.MultipleCommandAlias;
import org.bukkit.command.PluginCommand;
import org.bukkit.command.PluginIdentifiableCommand;
import org.bukkit.command.defaults.BukkitCommand;
import org.bukkit.configuration.ConfigurationSection;
import org.bukkit.configuration.file.YamlConfiguration;
import org.bukkit.help.GenericCommandHelpTopic;
import org.bukkit.help.HelpMap;
import org.bukkit.help.HelpTopic;
import org.bukkit.help.HelpTopicComparator;
import org.bukkit.help.HelpTopicFactory;
import org.bukkit.help.IndexHelpTopic;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** Help topics like the CraftBukkit help map, extended by help.yml in the server folder. */
@SuppressWarnings("deprecation")
public final class MagnetiteHelpMap extends AbstractHelpMap {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static final char ALT_COLOR_CODE = '&';

    private final Map<String, HelpTopic> topics = new TreeMap<>(HelpTopicComparator.topicNameComparatorInstance());
    private final Map<Class<?>, HelpTopicFactory<?>> factories = new HashMap<>();
    private final File folder;
    private YamlConfiguration yaml;
    private HelpTopic defaultTopic;

    /** Creates the help map from the help.yml in the server folder. */
    public MagnetiteHelpMap(File folder) {
        this.folder = folder;
        this.yaml = readYaml();
        this.defaultTopic = defaultIndex();
        HelpTopicFactory<MultipleCommandAlias> multiple = MultipleAliasTopic::new;
        factories.put(MultipleCommandAlias.class, multiple);
    }

    private YamlConfiguration readYaml() {
        File file = new File(folder, "help.yml");
        if (!file.isFile()) {
            return new YamlConfiguration();
        }
        try {
            YamlConfiguration loaded = new YamlConfiguration();
            loaded.load(file);
            return loaded;
        } catch (Exception e) {
            LOGGER.severe("Failed to load help.yml. Verify the yaml indentation is correct. Reverting to default help.yml.");
            return new YamlConfiguration();
        }
    }

    // The master index, every topic but the aliases and with help.yml maybe the commands too.
    private HelpTopic defaultIndex() {
        Predicate<HelpTopic> filter = topic -> !(topic instanceof AliasTopic);
        if (!yaml.getBoolean("command-topics-in-master-index", true)) {
            filter = filter.and(topic -> topic.getName().charAt(0) != '/');
        }
        Predicate<HelpTopic> keep = filter;
        return new IndexHelpTopic("Index", null, null, Collections2.filter(topics.values(), keep::test),
                "Use /help [n] to get page n of help.");
    }

    @Override
    public synchronized @Nullable HelpTopic getHelpTopic(String topicName) {
        if (topicName.isEmpty()) {
            return defaultTopic;
        }
        return topics.get(topicName);
    }

    @Override
    public synchronized Collection<HelpTopic> getHelpTopics() {
        return new ArrayList<>(topics.values());
    }

    @Override
    public synchronized void addTopic(HelpTopic topic) {
        topics.putIfAbsent(topic.getName(), topic);
    }

    @Override
    public synchronized void clear() {
        topics.clear();
    }

    @Override
    public List<String> getIgnoredPlugins() {
        return yaml.getStringList("ignore-plugins");
    }

    @Override
    public synchronized void registerHelpTopicFactory(Class<?> commandClass, HelpTopicFactory<?> factory) {
        if (!Command.class.isAssignableFrom(commandClass) && !CommandExecutor.class.isAssignableFrom(commandClass)) {
            throw new IllegalArgumentException("commandClass (" + commandClass.getName()
                    + ") must implement either Command or CommandExecutor");
        }
        factories.put(commandClass, factory);
    }

    /** Reads help.yml again and adds its general and index topics, before plugins enable. */
    public synchronized void initializeGeneralTopics() {
        yaml = readYaml();
        defaultTopic = defaultIndex();
        ConfigurationSection general = yaml.getConfigurationSection("general-topics");
        if (general != null) {
            for (String name : general.getKeys(false)) {
                ConfigurationSection section = general.getConfigurationSection(name);
                if (section != null) {
                    addTopic(new CustomTopic(name, colors(section.getString("shortText", "")),
                            colors(section.getString("fullText", "")), section.getString("permission", "")));
                }
            }
        }
        ConfigurationSection indexes = yaml.getConfigurationSection("index-topics");
        if (indexes != null) {
            for (String name : indexes.getKeys(false)) {
                ConfigurationSection section = indexes.getConfigurationSection(name);
                if (section == null) {
                    continue;
                }
                HelpTopic topic = new CustomIndexTopic(this, name, colors(section.getString("shortText", "")),
                        colors(section.getString("permission", "")), section.getStringList("commands"),
                        colors(section.getString("preamble", "")));
                if (name.equals("Default")) {
                    defaultTopic = topic;
                } else {
                    addTopic(topic);
                }
            }
        }
    }

    private static String colors(@Nullable String text) {
        return ChatColor.translateAlternateColorCodes(ALT_COLOR_CODE, text == null ? "" : text);
    }

    /** Builds the command topics like CraftBukkit once plugins are enabled, keeping old topics. */
    public synchronized void initializeCommands(CommandMap map, Collection<? extends Command> vanilla) {
        Set<String> ignored = new HashSet<>(getIgnoredPlugins());
        if (ignored.contains("All")) {
            return;
        }
        List<Command> commands = new ArrayList<>(map.getKnownCommands().values());
        commands.addAll(vanilla);
        for (Command command : commands) {
            if (inIgnoredPlugin(command, ignored)) {
                continue;
            }
            HelpTopic topic = fromFactory(command);
            addTopic(topic != null ? topic : new GenericCommandHelpTopic(command));
        }
        for (Command command : commands) {
            if (inIgnoredPlugin(command, ignored)) {
                continue;
            }
            for (String alias : command.getAliases()) {
                if (map.getCommand(alias) == command && !alias.equals(command.getLabel())) {
                    addTopic(new AliasTopic("/" + alias, "/" + command.getLabel(), this));
                }
            }
        }
        List<HelpTopic> aliases = new ArrayList<>();
        for (HelpTopic topic : topics.values()) {
            if (topic instanceof AliasTopic) {
                aliases.add(topic);
            }
        }
        if (!aliases.isEmpty()) {
            addTopic(new IndexHelpTopic("Aliases", "Lists command aliases", null, aliases));
        }
        Map<String, Set<HelpTopic>> plugins = new HashMap<>();
        for (Command command : commands) {
            String plugin = pluginName(command);
            HelpTopic topic = plugin == null ? null : topics.get("/" + command.getLabel());
            if (topic != null) {
                plugins.computeIfAbsent(plugin, k -> new TreeSet<>(HelpTopicComparator.helpTopicComparatorInstance()))
                        .add(topic);
            }
        }
        for (Map.Entry<String, Set<HelpTopic>> e : plugins.entrySet()) {
            addTopic(new IndexHelpTopic(e.getKey(), "All commands for " + e.getKey(), null, e.getValue(),
                    "Below is a list of all " + e.getKey() + " commands:"));
        }
        ConfigurationSection amended = yaml.getConfigurationSection("amended-topics");
        if (amended != null) {
            for (String name : amended.getKeys(false)) {
                ConfigurationSection section = amended.getConfigurationSection(name);
                HelpTopic topic = topics.get(name);
                if (section == null || topic == null) {
                    continue;
                }
                topic.amendTopic(colors(section.getString("shortText", "")), colors(section.getString("fullText", "")));
                String permission = section.getString("permission", "");
                if (permission != null && !permission.isEmpty()) {
                    topic.amendCanSee(permission);
                }
            }
        }
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private @Nullable HelpTopic fromFactory(Command command) {
        for (Map.Entry<Class<?>, HelpTopicFactory<?>> e : factories.entrySet()) {
            Class<?> type = e.getKey();
            boolean matches = type.isAssignableFrom(command.getClass())
                    || command instanceof PluginCommand plugin && type.isAssignableFrom(plugin.getExecutor().getClass());
            if (!matches) {
                continue;
            }
            try {
                return ((HelpTopicFactory) e.getValue()).createTopic(command);
            } catch (RuntimeException | LinkageError ex) {
                LOGGER.log(Level.WARNING, "Could not build the help topic of /" + command.getLabel(), ex);
                return null;
            }
        }
        return null;
    }

    private static @Nullable String pluginName(Command command) {
        if (command instanceof PluginIdentifiableCommand owned) {
            Plugin plugin = owned.getPlugin();
            return plugin == null ? null : plugin.getName();
        }
        if (command instanceof VanillaCommand vanilla) {
            return vanilla.root.gate() == VanillaCommands.GATE_VANILLA ? "Minecraft" : null;
        }
        if (command instanceof BukkitCommand) {
            return "Bukkit";
        }
        return null;
    }

    private static boolean inIgnoredPlugin(Command command, Set<String> ignored) {
        if (command instanceof BukkitCommand && ignored.contains("Bukkit")) {
            return true;
        }
        if (command instanceof PluginIdentifiableCommand owned) {
            Plugin plugin = owned.getPlugin();
            return plugin != null && ignored.contains(plugin.getName());
        }
        return false;
    }

    /** Stand ins for the vanilla commands Rust runs, so help lists them like Paper wrappers. */
    static List<Command> vanillaCommands(CommandMap map) {
        List<Command> out = new ArrayList<>();
        for (VanillaCommands.Root root : VanillaCommands.roots()) {
            if (root.label().indexOf(':') < 0 && map.getCommand(root.label()) == null) {
                VanillaCommand command = new VanillaCommand(root);
                command.register(map);
                out.add(command);
            }
        }
        return out;
    }

    // The operator level of a sender, from Rust for players.
    private static int opLevel(CommandSender sender) {
        if (sender instanceof MagnetitePlayer player) {
            int level = Native.opLevel(player.getEntityId());
            if (level >= 0) {
                return level;
            }
        }
        return sender.isOp() ? 4 : 0;
    }

    // A vanilla command as help sees it, never run through the command map.
    private static final class VanillaCommand extends Command {

        private final VanillaCommands.Root root;

        VanillaCommand(VanillaCommands.Root root) {
            super(root.label(), description(root), usage(root), List.of());
            this.root = root;
            if (!root.permission().isEmpty()) {
                setPermission(root.permission());
            }
        }

        private static String description(VanillaCommands.Root root) {
            if (root.gate() == VanillaCommands.GATE_VANILLA) {
                return "A Mojang provided command.";
            }
            return root.label().equals("tps") ? "Gets the current ticks per second for the server" : "";
        }

        private static String usage(VanillaCommands.Root root) {
            return root.gate() == VanillaCommands.GATE_VANILLA ? root.label() : "/" + root.label();
        }

        @Override
        public boolean execute(CommandSender sender, String commandLabel, String[] args) {
            return false;
        }

        @Override
        public boolean testPermissionSilent(CommandSender target) {
            return root.allowed(target, opLevel(target));
        }
    }

    // An alias that shows the topic of its command, like CraftBukkit's.
    private static final class AliasTopic extends HelpTopic {

        private final String aliasFor;
        private final HelpMap help;

        AliasTopic(String alias, String aliasFor, HelpMap help) {
            this.aliasFor = aliasFor;
            this.help = help;
            this.name = alias;
            this.shortText = ChatColor.YELLOW + "Alias for " + ChatColor.WHITE + aliasFor;
        }

        @Override
        public String getFullText(CommandSender forWho) {
            StringBuilder sb = new StringBuilder(shortText);
            HelpTopic target = help.getHelpTopic(aliasFor);
            if (target != null) {
                sb.append('\n').append(target.getFullText(forWho));
            }
            return sb.toString();
        }

        @Override
        public boolean canSee(CommandSender sender) {
            if (amendedPermission != null) {
                return sender.hasPermission(amendedPermission);
            }
            HelpTopic target = help.getHelpTopic(aliasFor);
            return target != null && target.canSee(sender);
        }
    }

    // A general topic from help.yml.
    private static final class CustomTopic extends HelpTopic {

        private final String permission;

        CustomTopic(String name, String shortText, String fullText, @Nullable String permission) {
            this.permission = permission == null ? "" : permission;
            this.name = name;
            this.shortText = shortText;
            this.fullText = shortText + "\n" + fullText;
        }

        @Override
        public boolean canSee(CommandSender sender) {
            if (sender instanceof ConsoleCommandSender || permission.isEmpty()) {
                return true;
            }
            return sender.hasPermission(permission);
        }
    }

    // An index topic from help.yml, filled the first time it is shown.
    private static final class CustomIndexTopic extends IndexHelpTopic {

        private final HelpMap help;
        private final List<String> commands;
        private boolean loaded;

        CustomIndexTopic(HelpMap help, String name, String shortText, String permission, List<String> commands,
                String preamble) {
            super(name, shortText, permission, new HashSet<>(), preamble);
            this.help = help;
            this.commands = commands;
        }

        @Override
        public String getFullText(CommandSender sender) {
            if (!loaded) {
                Set<HelpTopic> found = new TreeSet<>(HelpTopicComparator.helpTopicComparatorInstance());
                for (String command : commands) {
                    HelpTopic topic = help.getHelpTopic(command);
                    if (topic != null) {
                        found.add(topic);
                    }
                }
                setTopicsCollection(found);
                loaded = true;
            }
            return super.getFullText(sender);
        }
    }

    // The topic of a command that runs several commands in a row.
    private static final class MultipleAliasTopic extends HelpTopic {

        private final MultipleCommandAlias alias;

        MultipleAliasTopic(MultipleCommandAlias alias) {
            this.alias = alias;
            this.name = "/" + alias.getLabel();
            StringBuilder sb = new StringBuilder();
            Command[] targets = alias.getCommands();
            for (int i = 0; i < targets.length; i++) {
                if (i != 0) {
                    sb.append(ChatColor.GOLD).append(" > ").append(ChatColor.WHITE);
                }
                sb.append('/').append(targets[i].getLabel());
            }
            this.shortText = sb.toString();
            this.fullText = ChatColor.GOLD + "Alias for: " + ChatColor.WHITE + shortText;
        }

        @Override
        public boolean canSee(CommandSender sender) {
            if (amendedPermission != null) {
                return sender.hasPermission(amendedPermission);
            }
            if (sender instanceof ConsoleCommandSender) {
                return true;
            }
            for (Command command : alias.getCommands()) {
                if (!command.testPermissionSilent(sender)) {
                    return false;
                }
            }
            return true;
        }
    }
}
