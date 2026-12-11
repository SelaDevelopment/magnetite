package dev.magnetite.bridge.server;

import com.google.common.collect.Lists;
import dev.magnetite.bridge.plugin.PaperPluginMeta;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.JoinConfiguration;
import net.kyori.adventure.text.TextComponent;
import net.kyori.adventure.text.event.ClickEvent;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.TextColor;
import org.bukkit.Bukkit;
import org.bukkit.command.CommandSender;
import org.bukkit.command.defaults.BukkitCommand;
import org.bukkit.plugin.Plugin;

/** Paper plugins command, listing Paper and Bukkit plugins, ten names a line. */
final class PaperPluginsCommand extends BukkitCommand {

    private static final TextColor INFO_COLOR = TextColor.color(52, 159, 218);
    private static final Component SERVER_PLUGIN_INFO = Component.text("\u2139 What is a server plugin?", INFO_COLOR)
            .append(lines("""
                    Server plugins can add new behavior to your server!
                    You can find new plugins on Paper's plugin repository, Hangar.

                    https://hangar.papermc.io/
                    """));
    private static final Component LEGACY_PLUGIN_INFO = Component.text("\u2139 What is a legacy plugin?", INFO_COLOR)
            .append(lines("""
                    A legacy plugin is a plugin that was made on
                    very old unsupported versions of the game.

                    It is encouraged that you replace this plugin,
                    as they might not work in the future and may cause
                    performance issues.
                    """));
    private static final Component LEGACY_PLUGIN_STAR = Component.text('*', TextColor.color(255, 212, 42))
            .hoverEvent(LEGACY_PLUGIN_INFO);
    private static final Component INFO_ICON_START = Component.text("\u2139 ", INFO_COLOR);
    private static final Component PLUGIN_TICK = Component.text("- ", NamedTextColor.DARK_GRAY);
    private static final Component PLUGIN_TICK_EMPTY = Component.text(" ");

    PaperPluginsCommand() {
        super("plugins");
        this.description = "Gets a list of plugins running on the server";
        this.usageMessage = "/plugins";
        setPermission("bukkit.command.plugins");
        setAliases(List.of("pl"));
    }

    private static Component lines(String text) {
        TextComponent.Builder builder = Component.text();
        for (String line : text.split("\n")) {
            builder.append(Component.newline());
            builder.append(Component.text(line, NamedTextColor.WHITE));
        }
        return builder.build();
    }

    @Override
    public boolean execute(CommandSender sender, String currentAlias, String[] args) {
        if (!testPermission(sender)) {
            return true;
        }
        Map<String, Plugin> paper = new TreeMap<>(String.CASE_INSENSITIVE_ORDER);
        Map<String, Plugin> bukkit = new TreeMap<>(String.CASE_INSENSITIVE_ORDER);
        for (Plugin plugin : Bukkit.getPluginManager().getPlugins()) {
            String name = plugin.getPluginMeta().getDisplayName();
            if (plugin.getPluginMeta() instanceof PaperPluginMeta) {
                paper.put(name, plugin);
            } else {
                bukkit.put(name, plugin);
            }
        }
        sender.sendMessage(Component.text()
                .append(INFO_ICON_START.hoverEvent(SERVER_PLUGIN_INFO))
                .append(Component.text("Server Plugins (" + (paper.size() + bukkit.size()) + "):", NamedTextColor.WHITE))
                .build());
        if (!paper.isEmpty()) {
            sender.sendMessage(Component.text("Paper Plugins (" + paper.size() + "):", TextColor.color(2, 136, 209)));
        }
        for (Component line : format(paper)) {
            sender.sendMessage(line);
        }
        if (!bukkit.isEmpty()) {
            sender.sendMessage(Component.text("Bukkit Plugins (" + bukkit.size() + "):", TextColor.color(237, 129, 6)));
        }
        for (Component line : format(bukkit)) {
            sender.sendMessage(line);
        }
        return true;
    }

    // Ten names a line, the first line led by a dash and the rest by a space.
    private static List<Component> format(Map<String, Plugin> plugins) {
        List<Component> names = new ArrayList<>(plugins.size());
        for (Plugin plugin : plugins.values()) {
            names.add(name(plugin));
        }
        List<Component> out = new ArrayList<>();
        boolean first = true;
        for (List<Component> part : Lists.partition(names, 10)) {
            Component line = first ? Component.space().append(PLUGIN_TICK) : PLUGIN_TICK_EMPTY;
            first = false;
            out.add(line.append(Component.join(JoinConfiguration.commas(true), part)));
        }
        return out;
    }

    @SuppressWarnings("deprecation")
    private static Component name(Plugin plugin) {
        TextComponent.Builder builder = Component.text();
        if (!(plugin.getPluginMeta() instanceof PaperPluginMeta) && plugin.getDescription().getAPIVersion() == null) {
            builder.append(LEGACY_PLUGIN_STAR);
        }
        String name = plugin.getPluginMeta().getName();
        builder.append(Component.text(name, plugin.isEnabled() ? NamedTextColor.GREEN : NamedTextColor.RED)
                .clickEvent(ClickEvent.runCommand("/version " + name)));
        return builder.build();
    }

    @Override
    public List<String> tabComplete(CommandSender sender, String alias, String[] args) {
        return List.of();
    }
}
