package dev.magnetite.bridge;

import com.mojang.brigadier.arguments.StringArgumentType;
import com.mojang.brigadier.tree.LiteralCommandNode;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import io.papermc.paper.command.brigadier.Commands;
import io.papermc.paper.command.brigadier.MessageComponentSerializer;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEvents;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.function.BiConsumer;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.player.AsyncPlayerChatEvent;
import org.bukkit.event.player.PlayerJoinEvent;
import org.bukkit.event.player.PlayerMoveEvent;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionDefault;
import org.bukkit.plugin.Plugin;

/** Listeners and commands the bridge harness checks, owned by its dummy plugin. */
@SuppressWarnings("deprecation")
final class HarnessCommands implements Listener {

    /** Handlers that ran on another thread than Bukkit promises. */
    static final List<String> WRONG_THREAD = new CopyOnWriteArrayList<>();

    /** The system property whose consumer the dummy plugin calls when it enables. */
    static final String ON_ENABLE = "magnetite.test.on-enable";

    private static final String PREFIX = "harness";

    private HarnessCommands() {
    }

    static void register(Plugin owner) {
        Bukkit.getPluginManager().registerEvents(new HarnessCommands(), owner);
        if (Bukkit.getPluginManager().getPermission("harness.admin") == null) {
            Bukkit.getPluginManager().addPermission(new Permission("harness.admin", PermissionDefault.OP));
        }
        Bukkit.getCommandMap().register(PREFIX, new Demo());
        Bukkit.getCommandMap().register(PREFIX, command("/demowand", (sender, label) -> sender.sendMessage(label)));
        Command admin = command("demoadmin", (sender, label) -> sender.sendMessage(label));
        admin.setPermission("harness.admin");
        Bukkit.getCommandMap().register(PREFIX, admin);
        owner.getLifecycleManager().registerEventHandler(LifecycleEvents.COMMANDS,
                event -> event.registrar().register(brigadier(), "A whole line suggestion", List.of()));
    }

    private static void expectThread(String where, boolean primary) {
        if (Bukkit.isPrimaryThread() != primary) {
            WRONG_THREAD.add(where + " on " + Thread.currentThread().getName());
        }
    }

    @EventHandler
    public void onJoin(PlayerJoinEvent event) {
        expectThread("join", true);
        event.getPlayer().sendMessage("Hello " + event.getPlayer().getName());
    }

    @EventHandler
    public void onMove(PlayerMoveEvent event) {
        expectThread("move", true);
        event.setCancelled(event.getTo().getX() > 200);
    }

    @EventHandler
    public void onChat(AsyncPlayerChatEvent event) {
        expectThread("chat", false);
        event.setCancelled(event.getMessage().equals("blocked"));
        event.setFormat("[chat] %s: %s");
    }

    private static Command command(String name, BiConsumer<CommandSender, String> run) {
        return new Command(name) {
            @Override
            public boolean execute(CommandSender sender, String label, String[] args) {
                run.accept(sender, label);
                return true;
            }
        };
    }

    private static LiteralCommandNode<CommandSourceStack> brigadier() {
        return Commands.literal("demobrig")
                .then(Commands.argument("text", StringArgumentType.greedyString())
                        .suggests((context, builder) -> {
                            if ("say hello".startsWith(builder.getRemaining())) {
                                builder.suggest("say hello",
                                        MessageComponentSerializer.message().serialize(Component.text("greeting")));
                            }
                            return builder.buildFuture();
                        })
                        .executes(context -> {
                            context.getSource().getSender()
                                    .sendMessage("demobrig " + context.getArgument("text", String.class));
                            return 1;
                        }))
                .build();
    }

    /** Answers pings with its thread and completes its words. */
    private static final class Demo extends Command {

        Demo() {
            super("demo");
        }

        @Override
        public boolean execute(CommandSender sender, String label, String[] args) {
            expectThread("command", true);
            if (args[0].equals("announce")) {
                Bukkit.broadcastMessage("announce " + args[1] + " from " + sender.getName());
            } else {
                sender.sendMessage("pong tick=" + Bukkit.getCurrentTick() + " thread="
                        + Thread.currentThread().getName() + " primary=" + Bukkit.isPrimaryThread());
            }
            return true;
        }

        @Override
        public List<String> tabComplete(CommandSender sender, String label, String[] args) {
            expectThread("completion", true);
            return List.of("announce", "ping", "tail", "team").stream()
                    .filter(word -> word.startsWith(args[args.length - 1])).toList();
        }
    }
}
