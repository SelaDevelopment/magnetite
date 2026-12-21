package dev.magnetite.bridge.server;

import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.sun.management.HotSpotDiagnosticMXBean;
import dev.magnetite.bridge.plugin.PaperPluginMeta;
import java.io.File;
import java.io.IOException;
import java.lang.management.ManagementFactory;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.LocalDateTime;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.TreeSet;
import java.util.logging.Level;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.ClickEvent;
import net.kyori.adventure.text.event.HoverEvent;
import net.kyori.adventure.text.format.NamedTextColor;
import org.bukkit.Bukkit;
import org.bukkit.Chunk;
import org.bukkit.Location;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Player;
import org.bukkit.event.HandlerList;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.meta.ItemMeta;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionDefault;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.RegisteredListener;
import org.jspecify.annotations.Nullable;

/** Paper paper command with the subcommands that work on Magnetite. */
final class PaperCommand extends Command {

    private static final String BASE_PERM = "bukkit.command.paper.";
    private static final DateTimeFormatter FILE_TIME = DateTimeFormatter.ofPattern("yyyy-MM-dd_HH-mm-ss");
    private static final List<String> SUBCOMMANDS = List.of(
            "chunkinfo", "dumpitem", "dumplisteners", "dumpplugins", "entity", "fixlight", "heap", "mobcaps",
            "playermobcaps", "reload", "syncloadinfo", "version");
    private static final Map<String, String> ALIASES = Map.of("ver", "version");

    PaperCommand(String name) {
        super(name);
        this.description = "Paper related commands";
        this.usageMessage = "/paper [" + String.join(" | ", SUBCOMMANDS) + "]";
        List<String> permissions = new ArrayList<>();
        permissions.add("bukkit.command.paper");
        for (String sub : SUBCOMMANDS) {
            permissions.add(BASE_PERM + sub);
        }
        setPermission(String.join(";", permissions));
        permissions.add(BASE_PERM + "debug");
        permissions.add(BASE_PERM + "holderinfo");
        for (String perm : permissions) {
            try {
                Bukkit.getPluginManager().addPermission(new Permission(perm, PermissionDefault.OP));
            } catch (IllegalArgumentException ignored) {
                // Already there after a reload.
            }
        }
    }

    private static boolean allowed(CommandSender sender, String sub) {
        return sender.hasPermission(BASE_PERM + sub) || sender.hasPermission("bukkit.command.paper");
    }

    private static @Nullable String resolve(String arg) {
        String sub = arg.toLowerCase(Locale.ROOT);
        sub = ALIASES.getOrDefault(sub, sub);
        return SUBCOMMANDS.contains(sub) ? sub : null;
    }

    @Override
    public List<String> tabComplete(CommandSender sender, String alias, String[] args, @Nullable Location location) {
        if (args.length <= 1) {
            String last = args.length == 0 ? "" : args[0].toLowerCase(Locale.ROOT);
            List<String> out = new ArrayList<>();
            for (String sub : SUBCOMMANDS) {
                if (sub.startsWith(last) && allowed(sender, sub)) {
                    out.add(sub);
                }
            }
            return out;
        }
        String sub = resolve(args[0]);
        if (sub == null) {
            return List.of();
        }
        String[] rest = Arrays.copyOfRange(args, 1, args.length);
        String last = rest[rest.length - 1].toLowerCase(Locale.ROOT);
        List<String> options = switch (sub) {
            case "entity" -> rest.length == 1 ? List.of("help", "list")
                    : rest.length == 2 ? entityNames() : rest.length == 3 ? worldNames() : List.of();
            case "dumplisteners" -> rest.length == 1 ? List.of("tofile") : List.of();
            case "mobcaps", "playermobcaps", "chunkinfo", "syncloadinfo" -> PaperDebugCommands.options(sender, sub, rest);
            default -> List.of();
        };
        List<String> out = new ArrayList<>();
        for (String option : options) {
            if (option.toLowerCase(Locale.ROOT).startsWith(last)) {
                out.add(option);
            }
        }
        return out;
    }

    private static List<String> entityNames() {
        List<String> out = new ArrayList<>();
        for (EntityType type : Registry.ENTITY_TYPE) {
            out.add(type.getKey().toString());
        }
        return out;
    }

    private static List<String> worldNames() {
        List<String> out = new ArrayList<>();
        for (World world : Bukkit.getWorlds()) {
            out.add(world.getName());
        }
        return out;
    }

    @Override
    public boolean execute(CommandSender sender, String commandLabel, String[] args) {
        if (!testPermission(sender)) {
            return true;
        }
        String sub = args.length == 0 ? null : resolve(args[0]);
        if (sub == null) {
            sender.sendMessage(Component.text("Usage: " + usageMessage, NamedTextColor.RED));
            return false;
        }
        if (!allowed(sender, sub)) {
            sender.sendMessage(Bukkit.permissionMessage());
            return true;
        }
        String[] rest = Arrays.copyOfRange(args, 1, args.length);
        switch (sub) {
            case "version" -> {
                Command version = Bukkit.getCommandMap().getCommand("version");
                if (version != null) {
                    version.execute(sender, commandLabel, new String[0]);
                }
            }
            case "heap" -> heap(sender);
            case "reload" -> reload(sender);
            case "entity" -> entity(sender, rest);
            case "dumpplugins" -> dumpPlugins(sender);
            case "dumplisteners" -> dumpListeners(sender, rest);
            case "dumpitem" -> dumpItem(sender);
            case "mobcaps" -> PaperDebugCommands.mobcaps(sender, rest);
            case "playermobcaps" -> PaperDebugCommands.playerMobcaps(sender, rest);
            case "chunkinfo" -> PaperDebugCommands.chunkInfo(sender, rest);
            case "fixlight" -> PaperDebugCommands.fixLight(sender, rest);
            case "syncloadinfo" -> PaperDebugCommands.syncLoadInfo(sender, rest);
            default -> sender.sendMessage(Component.text("Usage: " + usageMessage, NamedTextColor.RED));
        }
        return true;
    }

    private static File serverDir() {
        return Bukkit.getWorldContainer();
    }

    private static void heap(CommandSender sender) {
        Path dir = serverDir().toPath().resolve("dumps");
        String name = "heap-dump-" + DateTimeFormatter.ofPattern("yyyy-MM-dd_HH.mm.ss").format(LocalDateTime.now());
        Command.broadcastCommandMessage(sender, Component.text("Writing JVM heap data...", NamedTextColor.YELLOW));
        try {
            Files.createDirectories(dir);
            Path file = dir.resolve(name + ".hprof");
            ManagementFactory.getPlatformMXBean(HotSpotDiagnosticMXBean.class)
                    .dumpHeap(file.toString(), true);
            Command.broadcastCommandMessage(sender, Component.text("Heap dump saved to " + file, NamedTextColor.GREEN));
        } catch (IOException | RuntimeException e) {
            Bukkit.getLogger().log(Level.SEVERE, "Could not write heap", e);
            Command.broadcastCommandMessage(sender, Component.text("Failed to write heap dump, see server log for details",
                    NamedTextColor.RED));
        }
    }

    // Magnetite keeps no Paper configuration files.
    private static void reload(CommandSender sender) {
        Command.broadcastCommandMessage(sender, Component.text("Please note that this command is not supported and may cause issues.",
                NamedTextColor.RED));
        Command.broadcastCommandMessage(sender, Component.text(
                "If you encounter any issues please use the /stop command to restart your server.", NamedTextColor.RED));
        Command.broadcastCommandMessage(sender, Component.text("Paper config reload complete.", NamedTextColor.GREEN));
    }

    private static void entity(CommandSender sender, String[] args) {
        if (args.length < 1 || !args[0].equalsIgnoreCase("list")) {
            sender.sendMessage(Component.text("Use /paper entity [list] help for more information on a specific command",
                    NamedTextColor.RED));
            return;
        }
        String filter = "*";
        if (args.length > 1) {
            if (args[1].equalsIgnoreCase("help")) {
                sender.sendMessage(Component.text(
                        "Use /paper entity list [filter] [worldName] to get entity info that matches the optional filter.",
                        NamedTextColor.RED));
                return;
            }
            filter = args[1];
        }
        String pattern = filter.replace("?", ".?").replace("*", ".*?");
        TreeSet<String> names = new TreeSet<>();
        for (String name : entityNames()) {
            if (name.matches(pattern)) {
                names.add(name);
            }
        }
        if (names.isEmpty()) {
            sender.sendMessage(Component.text("Invalid filter, does not match any entities. Use /paper entity list for a proper list",
                    NamedTextColor.RED));
            sender.sendMessage(Component.text("Usage: /paper entity list [filter] [worldName]", NamedTextColor.RED));
            return;
        }
        String worldName;
        if (args.length > 2) {
            worldName = args[2];
        } else if (sender instanceof Player player) {
            worldName = player.getWorld().getName();
        } else {
            sender.sendMessage(Component.text("Please specify the name of a world", NamedTextColor.RED));
            sender.sendMessage(Component.text("To do so without a filter, specify '*' as the filter", NamedTextColor.RED));
            sender.sendMessage(Component.text("Usage: /paper entity list [filter] [worldName]", NamedTextColor.RED));
            return;
        }
        World world = Bukkit.getWorld(worldName);
        if (world == null) {
            sender.sendMessage(Component.text("Could not load world for " + worldName + ". Please select a valid world.",
                    NamedTextColor.RED));
            sender.sendMessage(Component.text("Usage: /paper entity list [filter] [worldName]", NamedTextColor.RED));
            return;
        }
        Map<String, Integer> totals = new HashMap<>();
        Map<String, Map<Long, Integer>> chunks = new HashMap<>();
        for (Entity e : world.getEntities()) {
            String key = e.getType().getKey().toString();
            totals.merge(key, 1, Integer::sum);
            Chunk chunk = e.getLocation().getChunk();
            long pos = ((long) chunk.getX() << 32) | (chunk.getZ() & 0xFFFFFFFFL);
            chunks.computeIfAbsent(key, k -> new HashMap<>()).merge(pos, 1, Integer::sum);
        }
        if (names.size() == 1) {
            String name = names.first();
            Integer total = totals.get(name);
            if (total == null) {
                sender.sendMessage(Component.text("No entities found.", NamedTextColor.RED));
                return;
            }
            sender.sendMessage("Entity: " + name + " Total Ticking: " + total + ", Total Non-Ticking: 0");
            chunks.get(name).entrySet().stream()
                    .sorted((a, b) -> !a.getValue().equals(b.getValue()) ? b.getValue() - a.getValue()
                            : Long.compare(a.getKey(), b.getKey()))
                    .limit(10)
                    .forEach(e -> {
                        int cx = (int) (e.getKey() >> 32);
                        int cz = (int) (long) e.getKey();
                        int x = (cx << 4) + 8;
                        int z = (cz << 4) + 8;
                        int y = world.getHighestBlockYAt(x, z) + 1;
                        sender.sendMessage(Component.text("  " + e.getValue() + ": " + cx + ", " + cz + " (Ticking)")
                                .hoverEvent(HoverEvent.showText(Component.text("Click to teleport to chunk", NamedTextColor.GREEN)))
                                .clickEvent(ClickEvent.runCommand("/minecraft:execute as @s in " + world.getKey()
                                        + " run tp " + x + " " + y + " " + z)));
                    });
            return;
        }
        List<Map.Entry<String, Integer>> found = new ArrayList<>();
        for (Map.Entry<String, Integer> e : totals.entrySet()) {
            if (names.contains(e.getKey())) {
                found.add(e);
            }
        }
        found.sort((a, b) -> !a.getValue().equals(b.getValue()) ? b.getValue() - a.getValue()
                : a.getKey().compareTo(b.getKey()));
        if (found.isEmpty()) {
            sender.sendMessage(Component.text("No entities found.", NamedTextColor.RED));
            return;
        }
        int count = found.stream().mapToInt(Map.Entry::getValue).sum();
        sender.sendMessage("Total Ticking: " + count + ", Total Non-Ticking: 0");
        for (Map.Entry<String, Integer> e : found) {
            sender.sendMessage("  " + e.getValue() + " (0) : " + e.getKey());
        }
        sender.sendMessage("* First number is ticking entities, second number is non-ticking entities");
    }

    @SuppressWarnings("deprecation")
    private static void dumpPlugins(CommandSender sender) {
        Path parent = serverDir().toPath().resolve("debug");
        Path path = parent.resolve("plugin-info-" + FILE_TIME.format(LocalDateTime.now()) + ".txt");
        try {
            Files.createDirectories(parent);
            sender.sendMessage(Component.text("Writing plugin information to " + path, NamedTextColor.GREEN));
            JsonObject root = new JsonObject();
            JsonArray plugins = new JsonArray();
            for (Plugin plugin : Bukkit.getPluginManager().getPlugins()) {
                JsonObject entry = new JsonObject();
                entry.addProperty("name", plugin.getPluginMeta().getName());
                entry.addProperty("version", plugin.getPluginMeta().getVersion());
                entry.addProperty("enabled", plugin.isEnabled());
                entry.addProperty("type", plugin.getPluginMeta() instanceof PaperPluginMeta
                        ? "paper" : "spigot");
                entry.addProperty("main", plugin.getPluginMeta().getMainClass());
                JsonArray depends = new JsonArray();
                plugin.getPluginMeta().getPluginDependencies().forEach(depends::add);
                entry.add("depends", depends);
                JsonArray soft = new JsonArray();
                plugin.getPluginMeta().getPluginSoftDependencies().forEach(soft::add);
                entry.add("softdepends", soft);
                plugins.add(entry);
            }
            root.add("plugins", plugins);
            Files.writeString(path, new GsonBuilder().setPrettyPrinting().create().toJson(root), StandardCharsets.UTF_8);
            sender.sendMessage(Component.text("Successfully written plugin debug information!", NamedTextColor.GREEN));
        } catch (IOException | RuntimeException e) {
            sender.sendMessage(Component.text("Failed to write plugin information! See the console for more info.",
                    NamedTextColor.RED));
            Bukkit.getLogger().log(Level.WARNING, "Error occurred while dumping plugin info", e);
        }
    }

    private static void dumpListeners(CommandSender sender, String[] args) {
        if (args.length == 0) {
            sender.sendMessage(Component.text("Usage: /paper dumplisteners tofile|<className>", NamedTextColor.RED));
            return;
        }
        String className = args[0];
        if (className.equals("tofile")) {
            listenersToFile(sender);
            return;
        }
        try {
            HandlerList handlers = (HandlerList) Class.forName(className).getMethod("getHandlerList").invoke(null);
            RegisteredListener[] listeners = handlers.getRegisteredListeners();
            if (listeners.length == 0) {
                sender.sendMessage(Component.text(className + " does not have any registered listeners."));
                return;
            }
            sender.sendMessage(Component.text("Listeners for " + className + ":"));
            for (RegisteredListener listener : listeners) {
                Component hover = Component.text("Priority: " + listener.getPriority().name() + " ("
                                + listener.getPriority().getSlot() + ")", NamedTextColor.WHITE)
                        .append(Component.newline())
                        .append(Component.text("Listener: " + listener.getListener()))
                        .append(Component.newline())
                        .append(Component.text("Ignoring cancelled: " + listener.isIgnoringCancelled()));
                sender.sendMessage(Component.text(listener.getPlugin().getName(), NamedTextColor.GREEN)
                        .append(Component.space())
                        .append(Component.text("(" + listener.getListener().getClass().getName() + ")", NamedTextColor.GRAY)
                                .hoverEvent(hover)));
            }
            sender.sendMessage(Component.text("Total listeners: " + listeners.length));
        } catch (ClassNotFoundException e) {
            sender.sendMessage(Component.text("Unable to find a class named '" + className
                    + "'. Make sure to use the fully qualified name.", NamedTextColor.RED));
        } catch (NoSuchMethodException e) {
            sender.sendMessage(Component.text("Class '" + className + "' does not have a valid getHandlerList method.",
                    NamedTextColor.RED));
        } catch (ReflectiveOperationException | ClassCastException e) {
            sender.sendMessage(Component.text("Something went wrong, see the console for more details.", NamedTextColor.RED));
            Bukkit.getLogger().log(Level.WARNING, "Error occurred while dumping listeners for class " + className, e);
        }
    }

    private static void listenersToFile(CommandSender sender) {
        Path parent = serverDir().toPath().resolve("debug");
        Path path = parent.resolve("listeners-" + FILE_TIME.format(LocalDateTime.now()) + ".txt");
        sender.sendMessage(Component.text("Writing listeners into directory", NamedTextColor.GREEN)
                .append(Component.space())
                .append(Component.text(parent.toString(), NamedTextColor.WHITE)));
        StringBuilder out = new StringBuilder();
        // Handler lists do not know their event class.
        int index = 0;
        for (HandlerList list : HandlerList.getHandlerLists()) {
            RegisteredListener[] listeners = list.getRegisteredListeners();
            index++;
            if (listeners.length == 0) {
                continue;
            }
            out.append("Handler list ").append(index).append('\n');
            for (RegisteredListener listener : listeners) {
                out.append(" - ").append(listener.getPlugin().getName()).append(' ')
                        .append(listener.getPriority()).append(' ')
                        .append(listener.getListener().getClass().getName()).append('\n');
            }
        }
        try {
            Files.createDirectories(parent);
            Files.writeString(path, out.toString(), StandardCharsets.UTF_8);
            sender.sendMessage(Component.text("Successfully written listeners into", NamedTextColor.GREEN)
                    .append(Component.space())
                    .append(Component.text(path.toString(), NamedTextColor.WHITE)));
        } catch (IOException e) {
            sender.sendMessage(Component.text("Failed to write dumped listener! See the console for more info.",
                    NamedTextColor.RED));
            Bukkit.getLogger().log(Level.WARNING, "Error occurred while dumping listeners", e);
        }
    }

    private static void dumpItem(CommandSender sender) {
        if (!(sender instanceof Player player)) {
            sender.sendMessage("Only players can use this command");
            return;
        }
        ItemStack item = player.getInventory().getItemInMainHand();
        String text = item.getType().getKey().toString();
        try {
            ItemMeta meta = item.getItemMeta();
            if (meta != null) {
                text += meta.getAsComponentString();
            }
        } catch (RuntimeException e) {
            Bukkit.getLogger().log(Level.FINE, "Item components are not readable", e);
        }
        sender.sendMessage(Component.text(text)
                .hoverEvent(HoverEvent.showText(Component.text("Click to copy to clipboard", NamedTextColor.WHITE)))
                .clickEvent(ClickEvent.copyToClipboard(text)));
    }
}
