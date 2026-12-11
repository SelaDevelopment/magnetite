package dev.magnetite.testplugin;

import com.mojang.brigadier.arguments.StringArgumentType;
import com.mojang.brigadier.tree.LiteralCommandNode;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import io.papermc.paper.command.brigadier.Commands;
import io.papermc.paper.command.brigadier.MessageComponentSerializer;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEvents;
import java.util.List;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Player;
import org.bukkit.plugin.java.JavaPlugin;

/** Command tree checks, a Brigadier command with a whole line suggestion and permission grants. */
final class CommandChecks {

    private CommandChecks() {
    }

    /** Registers mtbrig, whose text argument suggests a whole phrase with a tooltip. */
    static void register(JavaPlugin plugin) {
        plugin.getLifecycleManager().registerEventHandler(LifecycleEvents.COMMANDS,
                event -> event.registrar().register(command(), "Brigadier completion check", List.of()));
    }

    private static LiteralCommandNode<CommandSourceStack> command() {
        return Commands.literal("mtbrig")
                .then(Commands.argument("text", StringArgumentType.greedyString())
                        .suggests((context, builder) -> {
                            if ("say hello".startsWith(builder.getRemaining())) {
                                builder.suggest("say hello",
                                        MessageComponentSerializer.message().serialize(Component.text("greeting")));
                            }
                            return builder.buildFuture();
                        })
                        .executes(context -> {
                            context.getSource().getSender().sendMessage(
                                    "mtbrig " + context.getArgument("text", String.class));
                            return 1;
                        }))
                .build();
    }

    /** Grants or takes a permission from a player through an attachment, then recalculates. */
    static void grant(JavaPlugin plugin, CommandSender sender, String[] args) {
        if (args.length < 3) {
            sender.sendMessage("grant needs a player and a permission");
            return;
        }
        Player target = Bukkit.getPlayerExact(args[1]);
        if (target == null) {
            sender.sendMessage("grant no player " + args[1]);
            return;
        }
        boolean value = args.length < 4 || Boolean.parseBoolean(args[3]);
        target.addAttachment(plugin, args[2], value);
        target.recalculatePermissions();
        sender.sendMessage("grant " + args[2] + " " + value + " " + target.hasPermission(args[2]));
    }
}
