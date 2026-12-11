package dev.magnetite.testplugin;

import com.destroystokyo.paper.event.brigadier.AsyncPlayerSendCommandsEvent;
import com.mojang.brigadier.tree.RootCommandNode;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import io.papermc.paper.command.brigadier.Commands;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.command.RemoteConsoleCommandSender;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.plugin.java.JavaPlugin;

/** Console and RCON checks plus a command tree listener that adds and hides root nodes. */
final class ConsoleChecks implements Listener {

    private ConsoleChecks() {
    }

    /** Registers the commands and the listener. */
    static void register(JavaPlugin plugin) {
        Bukkit.getCommandMap().register("magnetitetest", new Command("/mtwand") {
            @Override
            public boolean execute(CommandSender sender, String label, String[] args) {
                Bukkit.broadcast(Component.text("wand " + label + " " + sender.getName()));
                sender.sendMessage("wand " + label);
                return true;
            }
        });
        Bukkit.getCommandMap().register("magnetitetest", new Command("mtrcon") {
            @Override
            public boolean execute(CommandSender sender, String label, String[] args) {
                sender.sendMessage("rcon " + (sender instanceof RemoteConsoleCommandSender));
                sender.sendMessage(Component.text("component"));
                Bukkit.dispatchCommand(sender, "difficulty");
                sender.sendMessage("after");
                return true;
            }
        });
        plugin.getServer().getPluginManager().registerEvents(new ConsoleChecks(), plugin);
    }

    /** Adds a client only node and hides the vanilla trigger command, acting once like Paper. */
    @EventHandler
    @SuppressWarnings("unchecked")
    public void onSendCommands(AsyncPlayerSendCommandsEvent<?> event) {
        if (!event.isAsynchronous() && event.hasFiredAsync()) {
            return;
        }
        RootCommandNode<CommandSourceStack> root = (RootCommandNode<CommandSourceStack>) (RootCommandNode<?>) event.getCommandNode();
        root.addChild(Commands.literal("mtsent").then(Commands.literal("alpha")).build());
        root.getChildren().removeIf(node -> node.getName().equals("trigger"));
    }
}
