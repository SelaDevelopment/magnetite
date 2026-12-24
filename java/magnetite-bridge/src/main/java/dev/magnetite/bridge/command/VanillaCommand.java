package dev.magnetite.bridge.command;

import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.server.MagnetiteServer;
import java.util.List;
import java.util.Map;
import org.bukkit.Bukkit;
import org.bukkit.command.Command;
import org.bukkit.command.CommandMap;
import org.bukkit.command.CommandSender;
import org.bukkit.command.defaults.BukkitCommand;
import org.jspecify.annotations.Nullable;

/** A command Rust runs. Plugins find it in the command map. */
public final class VanillaCommand extends BukkitCommand {

    private final VanillaCommands.Root root;

    private VanillaCommand(VanillaCommands.Root root) {
        super(root.label(), description(root), usage(root), List.of());
        this.root = root;
        if (!root.permission().isEmpty()) {
            setPermission(root.permission());
        }
    }

    /** Puts every command Rust runs into a command map. */
    public static void registerAll(CommandMap map) {
        Map<String, Command> known = map.getKnownCommands();
        for (VanillaCommands.Root root : VanillaCommands.roots()) {
            if (!known.containsKey(root.label())) {
                VanillaCommand command = new VanillaCommand(root);
                known.put(root.label(), command);
                command.register(map);
            }
        }
    }

    /** Returns the command unless Rust runs it. */
    public static @Nullable Command notVanilla(@Nullable Command command) {
        return command instanceof VanillaCommand ? null : command;
    }

    /** Tells whether the command comes with the game. */
    public boolean mojang() {
        return root.gate() == VanillaCommands.GATE_VANILLA;
    }

    private static String description(VanillaCommands.Root root) {
        if (root.gate() == VanillaCommands.GATE_VANILLA) {
            return "A Mojang provided command.";
        }
        return root.label().equals("tps") ? "Gets the current ticks per second for the server" : root.description();
    }

    private static String usage(VanillaCommands.Root root) {
        return root.gate() == VanillaCommands.GATE_VANILLA ? root.label() : "/" + root.label();
    }

    // The operator level of a sender.
    private static int opLevel(CommandSender sender) {
        if (sender instanceof MagnetitePlayer player) {
            int level = Native.opLevel(player.getEntityId());
            if (level >= 0) {
                return level;
            }
        }
        return sender.isOp() ? 4 : 0;
    }

    @Override
    public boolean execute(CommandSender sender, String commandLabel, String[] args) {
        if (testPermission(sender) && Bukkit.getServer() instanceof MagnetiteServer server) {
            String line = args.length == 0 ? commandLabel : commandLabel + " " + String.join(" ", args);
            server.dispatchVanilla(sender, line);
        }
        return true;
    }

    @Override
    public boolean testPermissionSilent(CommandSender target) {
        return root.allowed(target, opLevel(target));
    }

    /** Plugins may take the label. */
    @Override
    public boolean canBeOverriden() {
        return true;
    }
}
