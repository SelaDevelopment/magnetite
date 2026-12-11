package dev.magnetite.bridge.command;

import io.papermc.paper.plugin.configuration.PluginMeta;
import java.util.List;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.command.PluginIdentifiableCommand;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** One root label of the Brigadier dispatcher in the Bukkit command map, like Paper does. */
public final class BrigadierCommand extends Command implements PluginIdentifiableCommand {

    private final MagnetiteCommands commands;
    private final @Nullable PluginMeta owner;

    BrigadierCommand(MagnetiteCommands commands, String label, @Nullable PluginMeta owner, @Nullable String description) {
        super(label, description == null ? "" : description, "/" + label, List.of());
        this.commands = commands;
        this.owner = owner;
    }

    /** Runs a full command line, keeping its exact spacing. */
    public int run(CommandSender sender, String line) {
        return commands.run(sender, line);
    }

    @Override
    public boolean execute(CommandSender sender, String commandLabel, String[] args) {
        commands.run(sender, line(args));
        return true;
    }

    @Override
    public List<String> tabComplete(CommandSender sender, String alias, String[] args) {
        return commands.complete(sender, line(args));
    }

    @Override
    public List<String> tabComplete(CommandSender sender, String alias, String[] args, @Nullable Location location) {
        return commands.complete(sender, line(args));
    }

    private String line(String[] args) {
        return args.length == 0 ? getName() : getName() + " " + String.join(" ", args);
    }

    @Override
    public boolean testPermissionSilent(CommandSender target) {
        return commands.canUse(getName(), target);
    }

    @Override
    public boolean testPermission(CommandSender target) {
        if (testPermissionSilent(target)) {
            return true;
        }
        target.sendMessage(Bukkit.permissionMessage());
        return false;
    }

    @Override
    public @Nullable Plugin getPlugin() {
        return owner == null ? null : Bukkit.getPluginManager().getPlugin(owner.getName());
    }
}
