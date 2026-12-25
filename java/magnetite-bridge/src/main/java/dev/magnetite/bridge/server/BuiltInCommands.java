package dev.magnetite.bridge.server;

import com.destroystokyo.paper.util.VersionFetcher;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.command.VanillaCommand;
import dev.magnetite.bridge.command.VanillaCommands;
import java.io.File;
import java.text.DecimalFormat;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.ClickEvent;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.TextColor;
import org.bukkit.Location;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.command.SimpleCommandMap;
import org.bukkit.command.defaults.VersionCommand;
import org.bukkit.configuration.ConfigurationSection;
import org.bukkit.configuration.file.YamlConfiguration;
import org.bukkit.entity.Player;
import org.bukkit.event.player.PlayerKickEvent;
import org.bukkit.util.permissions.DefaultPermissions;

/** The commands Paper and Spigot add themselves. */
@SuppressWarnings({"deprecation", "removal"})
final class BuiltInCommands {

    private BuiltInCommands() {
    }

    /** Registers what Paper registers before plugins load. */
    static void registerBeforePlugins(MagnetiteServer server) {
        SimpleCommandMap map = server.getCommandMap();
        map.register("restart", "spigot", new RestartCommand(server));
        map.register("paper", "paper", new PaperCommand("paper"));
        map.register("callback", "paper", new CallbackCommand("callback"));
        map.register("mspt", "paper", new MsptCommand("mspt", server));
        map.register("bukkit", new PaperPluginsCommand());
        map.register("bukkit", new VersionCommand("version"));
        VanillaCommand.registerAll(map);
    }

    /** Finishes the command map and permissions once POSTWORLD plugins are enabled. */
    static void registerAfterPlugins(MagnetiteServer server) {
        SimpleCommandMap map = server.getCommandMap();
        map.setFallbackCommands();
        map.registerServerAliases();
        DefaultPermissions.registerCorePermissions();
        VanillaCommands.registerPermissions();
        server.loadCustomPermissions();
        server.helpIndex().initializeCommands(map, MagnetiteHelpMap.vanillaCommands(map));
    }

    /** Paper's mspt command, the average, lowest and highest tick time over three windows. */
    static final class MsptCommand extends Command {

        private static final DecimalFormat FORMAT = new DecimalFormat("########0.0");
        private static final Component SLASH = Component.text("/");

        private final MagnetiteServer server;

        MsptCommand(String name, MagnetiteServer server) {
            super(name);
            this.server = server;
            this.description = "View server tick times";
            this.usageMessage = "/mspt";
            setPermission("bukkit.command.mspt");
        }

        @Override
        public List<String> tabComplete(CommandSender sender, String alias, String[] args, Location location) {
            return List.of();
        }

        @Override
        public boolean execute(CommandSender sender, String commandLabel, String[] args) {
            if (!testPermission(sender)) {
                return true;
            }
            List<Component> times = new ArrayList<>();
            times.addAll(eval(server.tickStats().lastTicks(100)));
            times.addAll(eval(server.tickStats().lastTicks(200)));
            times.addAll(eval(server.tickStats().lastTicks(1200)));
            sender.sendMessage(Component.text().content("Server tick times ").color(NamedTextColor.GOLD)
                    .append(Component.text().color(NamedTextColor.YELLOW).append(
                            Component.text("("),
                            Component.text("avg", NamedTextColor.GRAY),
                            Component.text("/"),
                            Component.text("min", NamedTextColor.GRAY),
                            Component.text("/"),
                            Component.text("max", NamedTextColor.GRAY),
                            Component.text(")")))
                    .append(
                            Component.text(" from last 5s"),
                            Component.text(",", NamedTextColor.GRAY),
                            Component.text(" 10s"),
                            Component.text(",", NamedTextColor.GRAY),
                            Component.text(" 1m"),
                            Component.text(":", NamedTextColor.YELLOW)));
            sender.sendMessage(Component.text().content("\u25F4 ").color(NamedTextColor.GOLD)
                    .append(Component.text().color(NamedTextColor.GRAY).append(
                            times.get(0), SLASH, times.get(1), SLASH, times.get(2),
                            Component.text(", ", NamedTextColor.YELLOW),
                            times.get(3), SLASH, times.get(4), SLASH, times.get(5),
                            Component.text(", ", NamedTextColor.YELLOW),
                            times.get(6), SLASH, times.get(7), SLASH, times.get(8))));
            return true;
        }

        private static List<Component> eval(long[] times) {
            long min = Integer.MAX_VALUE;
            long max = 0L;
            long total = 0L;
            for (long value : times) {
                if (value > 0L && value < min) {
                    min = value;
                }
                if (value > max) {
                    max = value;
                }
                total += value;
            }
            double avg = (double) total / (double) times.length * 1.0E-6D;
            return Arrays.asList(color(avg), color(min * 1.0E-6D), color(max * 1.0E-6D));
        }

        private static Component color(double millis) {
            NamedTextColor color = millis >= 50 ? NamedTextColor.RED
                    : millis >= 40 ? NamedTextColor.YELLOW : NamedTextColor.GREEN;
            return Component.text(FORMAT.format(millis), color);
        }
    }

    /** Spigot restart command that runs the spigot.yml script after stopping when it exists. */
    static final class RestartCommand extends Command {

        private final MagnetiteServer server;

        RestartCommand(MagnetiteServer server) {
            super("restart");
            this.server = server;
            this.description = "Restarts the server";
            this.usageMessage = "/restart";
            setPermission("bukkit.command.restart");
        }

        @Override
        public boolean execute(CommandSender sender, String currentAlias, String[] args) {
            if (testPermission(sender)) {
                server.queueInternalTask(() -> restart(server));
            }
            return true;
        }

        /** Restarts the server. */
        static void restart(MagnetiteServer server) {
            Logger logger = server.getLogger();
            YamlConfiguration spigot = YamlConfiguration.loadConfiguration(
                    new File(server.getWorldContainer(), "spigot.yml"));
            String scriptName = spigot.getString("settings.restart-script", "./start.sh");
            String message = spigot.getString("messages.restart", "Server is restarting");
            File script = new File(server.getWorldContainer(), scriptName);
            if (script.isFile()) {
                logger.info("Attempting to restart with " + scriptName);
                Thread hook = new Thread(() -> {
                    try {
                        String os = System.getProperty("os.name").toLowerCase(Locale.ROOT);
                        if (os.contains("win")) {
                            // The quotes keep the characters of the path away from cmd.
                            ProcessBuilder cmd = new ProcessBuilder(
                                    "cmd", "/c", "start", "\"\"", "cmd", "/k", "@\"%RESTART_SCRIPT%\"");
                            cmd.environment().put("RESTART_SCRIPT", script.getPath());
                            cmd.start();
                        } else {
                            new ProcessBuilder("sh", script.getPath()).start();
                        }
                    } catch (Exception e) {
                        logger.log(Level.SEVERE, "Could not run the restart script " + scriptName, e);
                    }
                }, "Restart script");
                hook.setDaemon(true);
                Runtime.getRuntime().addShutdownHook(hook);
            } else {
                logger.info("Startup script '" + scriptName + "' does not exist! Stopping server.");
            }
            Component reason = Text.fromLegacy(message);
            for (Player player : List.copyOf(server.getOnlinePlayers())) {
                player.kick(reason, PlayerKickEvent.Cause.RESTART_COMMAND);
            }
            server.stopWith(reason);
        }
    }

    /** Paper's callback command. */
    static final class CallbackCommand extends Command {

        CallbackCommand(String name) {
            super(name);
            this.description = "ClickEvent callback";
            this.usageMessage = "/callback <uuid>";
        }

        @Override
        public boolean execute(CommandSender sender, String commandLabel, String[] args) {
            if (args.length != 1) {
                return false;
            }
            UUID id;
            try {
                id = UUID.fromString(args[0]);
            } catch (IllegalArgumentException ignored) {
                return false;
            }
            ClickCallbacks.run(sender, id);
            return true;
        }
    }

    /** Gives the version command its status line. */
    static final class Fetcher implements VersionFetcher {

        @Override
        public long getCacheTime() {
            return 1000;
        }

        @Override
        public Component getVersionMessage() {
            if (HostCall.available()) {
                HostCall.Result r = HostCall.ask(HostCall.PAPER_INFO, 0, new Wire.Writer().i32(3).toBytes());
                if (r.ok()) {
                    Wire.Reader answer = r.reader();
                    return status(answer.i32(), answer.text(), answer.text());
                }
            }
            if (MinecraftVersion.BUILD == 0) {
                return status(0, "You are running a development version.", "");
            }
            return status(1, "You are running build " + MinecraftVersion.BUILD + ".", "");
        }

        // Shows the line of the server with a color for where it stands.
        static Component status(int standing, String line, String page) {
            return switch (standing) {
                case 0 -> Component.text(line, TextColor.color(0xFF5300));
                case 2 -> Component.text(line, NamedTextColor.GREEN);
                case 3 -> Component.text(line, NamedTextColor.YELLOW)
                        .appendNewline()
                        .append(Component.text("Download it at " + page, NamedTextColor.YELLOW)
                                .clickEvent(ClickEvent.openUrl(page)));
                default -> Component.text(line, NamedTextColor.YELLOW);
            };
        }
    }

    /** Reads the aliases section of commands.yml. */
    static Map<String, String[]> aliases(YamlConfiguration commands) {
        Map<String, String[]> result = new LinkedHashMap<>();
        ConfigurationSection section = commands.getConfigurationSection("aliases");
        if (section == null) {
            return result;
        }
        for (String key : section.getKeys(false)) {
            List<String> targets = section.isList(key) ? section.getStringList(key)
                    : List.of(String.valueOf(section.getString(key)));
            result.put(key, targets.toArray(new String[0]));
        }
        return result;
    }
}
