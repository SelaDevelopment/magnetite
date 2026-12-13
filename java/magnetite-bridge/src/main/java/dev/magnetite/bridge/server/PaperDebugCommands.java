package dev.magnetite.bridge.server;

import static net.kyori.adventure.text.Component.text;
import static net.kyori.adventure.text.format.NamedTextColor.AQUA;
import static net.kyori.adventure.text.format.NamedTextColor.BLUE;
import static net.kyori.adventure.text.format.NamedTextColor.DARK_AQUA;
import static net.kyori.adventure.text.format.NamedTextColor.GOLD;
import static net.kyori.adventure.text.format.NamedTextColor.GRAY;
import static net.kyori.adventure.text.format.NamedTextColor.GREEN;
import static net.kyori.adventure.text.format.NamedTextColor.RED;

import com.google.gson.Gson;
import com.google.gson.JsonObject;
import com.google.gson.stream.JsonWriter;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.world.MagnetiteWorld;
import java.io.File;
import java.io.IOException;
import java.io.StringWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.text.DecimalFormat;
import java.time.LocalDateTime;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.ToIntFunction;
import java.util.logging.Level;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.JoinConfiguration;
import net.kyori.adventure.text.TextComponent;
import net.kyori.adventure.text.format.TextColor;
import org.bukkit.Bukkit;
import org.bukkit.World;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Player;
import org.bukkit.entity.SpawnCategory;
import org.jspecify.annotations.Nullable;

/** Paper mobcaps, playermobcaps, chunkinfo, fixlight and syncloadinfo subcommands. */
final class PaperDebugCommands {

    private static final int MOBCAPS = 0;
    private static final int CHUNK_INFO = 1;
    private static final int FIX_LIGHT = 2;
    private static final int MAX_RADIUS = 32;
    private static final int MAGIC_NUMBER = 289;
    private static final ThreadLocal<DecimalFormat> ONE_DECIMAL_PLACES =
            ThreadLocal.withInitial(() -> new DecimalFormat("#,##0.0"));
    private static final DateTimeFormatter FILE_TIME = DateTimeFormatter.ofPattern("yyyy-MM-dd_HH.mm.ss");

    // Vanilla mob categories with their Paper colors and Bukkit spawn categories, in Paper order.
    private static final Map<String, TextColor> COLORS = new LinkedHashMap<>();
    private static final Map<String, SpawnCategory> SPAWN = Map.of(
            "monster", SpawnCategory.MONSTER,
            "creature", SpawnCategory.ANIMAL,
            "ambient", SpawnCategory.AMBIENT,
            "axolotls", SpawnCategory.AXOLOTL,
            "underground_water_creature", SpawnCategory.WATER_UNDERGROUND_CREATURE,
            "water_creature", SpawnCategory.WATER_ANIMAL,
            "water_ambient", SpawnCategory.WATER_AMBIENT);

    static {
        COLORS.put("monster", RED);
        COLORS.put("creature", GREEN);
        COLORS.put("ambient", GRAY);
        COLORS.put("axolotls", TextColor.color(0x7324FF));
        COLORS.put("underground_water_creature", TextColor.color(0x3541E6));
        COLORS.put("water_creature", TextColor.color(0x006EFF));
        COLORS.put("water_ambient", TextColor.color(0x00B3FF));
        COLORS.put("misc", TextColor.color(0x636363));
    }

    private PaperDebugCommands() {
    }

    /** Completions of the arguments after one of these subcommands. */
    static List<String> options(CommandSender sender, String sub, String[] args) {
        List<String> out = new ArrayList<>();
        if (args.length != 1) {
            return out;
        }
        switch (sub) {
            case "mobcaps", "chunkinfo" -> {
                if (sub.equals("chunkinfo")) {
                    out.add("*");
                }
                for (World world : Bukkit.getWorlds()) {
                    out.add(world.getName());
                }
                if (sub.equals("mobcaps")) {
                    out.add("*");
                }
            }
            case "playermobcaps" -> {
                for (Player player : Bukkit.getOnlinePlayers()) {
                    if (!(sender instanceof Player self) || self.canSee(player)) {
                        out.add(player.getName());
                    }
                }
            }
            case "syncloadinfo" -> out.add("clear");
            default -> {
            }
        }
        return out;
    }

    // Mobcaps

    static void mobcaps(CommandSender sender, String[] args) {
        List<World> worlds;
        if (args.length == 0) {
            if (sender instanceof Player player) {
                worlds = List.of(player.getWorld());
            } else {
                sender.sendMessage(text("Must specify a world! ex: '/paper mobcaps world'", RED));
                return;
            }
        } else if (args.length == 1) {
            String input = args[0];
            if (input.equals("*")) {
                worlds = Bukkit.getWorlds();
            } else {
                World world = Bukkit.getWorld(input);
                if (world == null) {
                    sender.sendMessage(text("'" + input + "' is not a valid world!", RED));
                    return;
                }
                worlds = List.of(world);
            }
        } else {
            sender.sendMessage(text("Too many arguments!", RED));
            return;
        }
        for (World world : worlds) {
            Wire.Reader in = call(world, new Wire.Writer().i32(MOBCAPS));
            int chunks = in == null ? 0 : in.i32();
            Map<String, Integer> counts = new LinkedHashMap<>();
            for (String category : COLORS.keySet()) {
                if (!category.equals("misc")) {
                    counts.put(category, in == null ? 0 : in.i32());
                }
            }
            Map<String, List<String>> types = new LinkedHashMap<>();
            for (String category : COLORS.keySet()) {
                List<String> keys = new ArrayList<>();
                int n = in == null ? 0 : in.i32();
                for (int i = 0; i < n; i++) {
                    keys.add(in.text());
                }
                types.put(category, keys);
            }
            sender.sendMessage(Component.join(JoinConfiguration.noSeparators(),
                    text("Mobcaps for world: "),
                    text(world.getName(), AQUA),
                    text(" (" + chunks + " spawnable chunks)")));
            sender.sendMessage(mobcapsComponent(types, counts, category -> globalLimit(world, category, chunks)));
        }
    }

    static void playerMobcaps(CommandSender sender, String[] args) {
        Player player;
        if (args.length == 0) {
            if (sender instanceof Player self) {
                player = self;
            } else {
                sender.sendMessage(text("Must specify a player! ex: '/paper playermobcount playerName'", RED));
                return;
            }
        } else if (args.length == 1) {
            player = Bukkit.getPlayerExact(args[0]);
            if (player == null) {
                sender.sendMessage(text("Could not find player named '" + args[0] + "'", RED));
                return;
            }
        } else {
            sender.sendMessage(text("Too many arguments!", RED));
            return;
        }
        // Natural spawning keeps one cap per world, like Paper with per player mob spawns off.
        sender.sendMessage(text("Use '/paper mobcaps' for worlds where per-player mob spawning is disabled.", RED));
    }

    // Like Paper NaturalSpawner globalLimitForCategory, the limit of the world scaled by the spawnable chunks.
    private static int globalLimit(World world, String category, int chunks) {
        SpawnCategory spawn = SPAWN.get(category);
        int limit = spawn == null ? -1 : world.getSpawnLimit(spawn);
        if (limit < 1) {
            return limit;
        }
        return limit * chunks / MAGIC_NUMBER;
    }

    private static Component mobcapsComponent(Map<String, List<String>> types, Map<String, Integer> counts,
            ToIntFunction<String> limits) {
        List<Component> lines = new ArrayList<>();
        for (Map.Entry<String, TextColor> entry : COLORS.entrySet()) {
            String category = entry.getKey();
            TextColor color = entry.getValue();
            List<Component> names = new ArrayList<>();
            for (String key : types.getOrDefault(category, List.of())) {
                names.add(Component.translatable(key));
            }
            Component hover = Component.join(JoinConfiguration.noSeparators(),
                    text("Entity types in category ", TextColor.color(0xE0E0E0)),
                    text(category, color),
                    text(':', GRAY),
                    Component.newline(),
                    Component.newline(),
                    Component.join(JoinConfiguration.separator(text(", ", GRAY)), names));
            Component name = text().content("  " + category).color(color).hoverEvent(hover).build();
            TextComponent.Builder line = text().append(name, text(": ", GRAY));
            int limit = limits.applyAsInt(category);
            if (limit != -1) {
                line.append(text(counts.getOrDefault(category, 0)), text("/", GRAY), text(limit));
            } else {
                line.append(text().append(text('n'), text("/", GRAY), text('a'))
                        .hoverEvent(text("This category does not naturally spawn.")));
            }
            lines.add(line.build());
        }
        return Component.join(JoinConfiguration.separator(Component.newline()), lines);
    }

    // Chunk info

    static void chunkInfo(CommandSender sender, String[] args) {
        List<World> worlds;
        if (args.length < 1 || args[0].equals("*")) {
            worlds = Bukkit.getWorlds();
        } else {
            worlds = new ArrayList<>(args.length);
            for (String arg : args) {
                World world = Bukkit.getWorld(arg);
                if (world == null) {
                    sender.sendMessage(text("World '" + arg + "' is invalid", RED));
                    return;
                }
                worlds.add(world);
            }
        }
        int[] all = new int[5];
        for (World world : worlds) {
            Wire.Reader in = call(world, new Wire.Writer().i32(CHUNK_INFO));
            int[] counts = new int[5];
            for (int i = 0; i < counts.length && in != null; i++) {
                counts[i] = in.i32();
                all[i] += counts[i];
            }
            sender.sendMessage(text().append(text("Chunks in ", BLUE), text(world.getName(), GREEN), text(":")));
            sender.sendMessage(chunkLine(counts));
        }
        if (worlds.size() > 1) {
            sender.sendMessage(text().append(text("Chunks in ", BLUE), text("all listed worlds", GREEN),
                    text(":", DARK_AQUA)));
            sender.sendMessage(chunkLine(all));
        }
    }

    private static Component chunkLine(int[] c) {
        return text().color(DARK_AQUA).append(
                text("Total: ", BLUE), text(c[0]),
                text(" Inactive: ", BLUE), text(c[1]),
                text(" Full: ", BLUE), text(c[2]),
                text(" Block Ticking: ", BLUE), text(c[3]),
                text(" Entity Ticking: ", BLUE), text(c[4])).build();
    }

    // Fix light

    static void fixLight(CommandSender sender, String[] args) {
        if (!(sender instanceof MagnetitePlayer player)) {
            sender.sendMessage(text("Only players can use this command", RED));
            return;
        }
        @Nullable Component post = null;
        int radius = 2;
        if (args.length > 0) {
            int parsed;
            try {
                parsed = Integer.parseInt(args[0]);
            } catch (NumberFormatException e) {
                sender.sendMessage(text("'" + args[0] + "' is not a valid number.", RED));
                return;
            }
            if (parsed < 0) {
                sender.sendMessage(text("Radius cannot be negative!", RED));
                return;
            }
            radius = Math.min(MAX_RADIUS, parsed);
            if (radius != parsed) {
                post = text("Radius '" + parsed + "' was not in the required range [0, " + MAX_RADIUS
                        + "], it was lowered to the maximum (" + MAX_RADIUS + " chunks).", RED);
            }
        }
        long start = System.nanoTime();
        Wire.Reader in = call(player.getWorld(), new Wire.Writer().i32(FIX_LIGHT).i32(player.getEntityId()).i32(radius));
        List<int[]> relit = new ArrayList<>();
        int count = in == null ? 0 : in.i32();
        for (int i = 0; i < count; i++) {
            relit.add(new int[] {in.i32(), in.i32()});
        }
        long end = System.nanoTime();
        DecimalFormat format = ONE_DECIMAL_PLACES.get();
        sender.sendMessage(text().color(DARK_AQUA).append(text("Relighting "), text(relit.size(), BLUE), text(" chunks")));
        for (int i = 0; i < relit.size(); i++) {
            int[] c = relit.get(i);
            sender.sendMessage(text().color(DARK_AQUA).append(
                    text("Relit chunk ", BLUE), text("[" + c[0] + ", " + c[1] + "]"),
                    text(", progress: ", BLUE), text(format.format(100.0 * (i + 1) / relit.size()) + "%")));
        }
        sender.sendMessage(text().color(DARK_AQUA).append(
                text("Relit ", BLUE), text(relit.size()),
                text(" chunks. Took ", BLUE), text(format.format(1.0e-6 * (end - start)) + "ms")));
        if (post != null) {
            sender.sendMessage(post);
        }
    }

    // Sync load info

    static void syncLoadInfo(CommandSender sender, String[] args) {
        if (!SyncLoadFinder.ENABLED) {
            sender.sendMessage(text().color(RED).append(text("This command requires the server startup flag '"),
                    text("-Dpaper.debug-sync-loads=true", GOLD), text("' to be set.")));
            return;
        }
        if (args.length > 0 && args[0].equals("clear")) {
            SyncLoadFinder.clear();
            sender.sendMessage(text("Sync load data cleared.", GRAY));
            return;
        }
        File file = new File(new File(Bukkit.getWorldContainer(), "debug"),
                "sync-load-info-" + FILE_TIME.format(LocalDateTime.now()) + ".txt");
        file.getParentFile().mkdirs();
        sender.sendMessage(text().color(GREEN).append(text("Writing sync load info to "), text(file.toString())));
        try {
            JsonObject data = SyncLoadFinder.serialize();
            StringWriter out = new StringWriter();
            JsonWriter json = new JsonWriter(out);
            json.setIndent(" ");
            new Gson().toJson(data, json);
            json.flush();
            Files.writeString(file.toPath(), out.toString(), StandardCharsets.UTF_8);
            sender.sendMessage(text("Successfully written sync load information!", GREEN));
        } catch (IOException | RuntimeException e) {
            sender.sendMessage(text("Failed to write sync load information! See the console for more info.", RED));
            Bukkit.getLogger().log(Level.WARNING, "Error occurred while dumping sync chunk load info", e);
        }
    }

    // The answer of the Paper information call for a world, null when Rust could not answer.
    private static Wire.@Nullable Reader call(World world, Wire.Writer input) {
        if (!HostCall.available() || !(world instanceof MagnetiteWorld w)) {
            return null;
        }
        HostCall.Result r = HostCall.call(HostCall.PAPER_INFO, w.rustId(), input.toBytes());
        return r.ok() ? r.reader() : null;
    }
}
