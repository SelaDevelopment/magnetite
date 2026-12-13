package dev.magnetite.papertest;

import com.mojang.brigadier.arguments.IntegerArgumentType;
import com.mojang.brigadier.arguments.StringArgumentType;
import com.mojang.brigadier.context.CommandContext;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import dev.magnetite.papertestlib.Greeter;
import io.papermc.paper.command.brigadier.BasicCommand;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import io.papermc.paper.command.brigadier.Commands;
import io.papermc.paper.command.brigadier.argument.ArgumentTypes;
import io.papermc.paper.command.brigadier.argument.resolvers.BlockPositionResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.selector.PlayerSelectorArgumentResolver;
import io.papermc.paper.event.player.AsyncChatEvent;
import io.papermc.paper.math.BlockPosition;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEvents;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Sound;
import org.bukkit.entity.Player;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.player.PlayerQuitEvent;
import org.bukkit.plugin.PluginDescriptionFile;
import org.bukkit.plugin.java.JavaPlugin;
import org.bukkit.scheduler.BukkitTask;
import org.bukkit.scheduler.BukkitWorker;
import org.bukkit.util.RayTraceResult;
import org.bukkit.util.Vector;

/** A Paper plugin that registers Brigadier commands and uses a class from its loader library. */
public final class PaperTestPlugin extends JavaPlugin implements Listener {

    private volatile String chatThread = "none";
    private volatile String lastQuit = "none";

    /** Creates the plugin. The server calls this. */
    public PaperTestPlugin() {
    }

    @Override
    public void onEnable() {
        getServer().getPluginManager().registerEvents(this, this);
        getLifecycleManager().registerEventHandler(LifecycleEvents.COMMANDS, event -> {
            Commands commands = event.registrar();
            commands.register(Commands.literal("ptest")
                    .then(Commands.literal("add")
                            .then(Commands.argument("a", IntegerArgumentType.integer())
                                    .then(Commands.argument("b", IntegerArgumentType.integer())
                                            .executes(ctx -> reply(ctx, "sum " + (IntegerArgumentType.getInteger(ctx, "a")
                                                    + IntegerArgumentType.getInteger(ctx, "b")))))))
                    .then(Commands.literal("greet")
                            .then(Commands.argument("target", ArgumentTypes.player())
                                    .executes(ctx -> {
                                        Player target = ctx.getArgument("target", PlayerSelectorArgumentResolver.class)
                                                .resolve(ctx.getSource()).getFirst();
                                        return reply(ctx, "greet " + target.getName());
                                    })))
                    .then(Commands.literal("pos")
                            .then(Commands.argument("at", ArgumentTypes.blockPosition())
                                    .executes(ctx -> {
                                        BlockPosition at = ctx.getArgument("at", BlockPositionResolver.class)
                                                .resolve(ctx.getSource());
                                        return reply(ctx, "pos " + at.blockX() + " " + at.blockY() + " " + at.blockZ());
                                    })))
                    .then(Commands.literal("mode")
                            .then(Commands.argument("mode", StringArgumentType.word())
                                    .suggests((ctx, builder) -> {
                                        for (String mode : List.of("alpha", "beta")) {
                                            if (mode.startsWith(builder.getRemainingLowerCase())) {
                                                builder.suggest(mode);
                                            }
                                        }
                                        return builder.buildFuture();
                                    })
                                    .executes(ctx -> reply(ctx, "mode " + StringArgumentType.getString(ctx, "mode")))))
                    .then(Commands.literal("info").executes(ctx -> reply(ctx, info())))
                    .then(Commands.literal("workers").executes(this::workers))
                    .then(Commands.literal("cookie").executes(this::cookie))
                    .then(Commands.literal("transferred").executes(ctx -> reply(ctx, "transferred "
                            + ctx.getSource().getPlayerOrThrow().isTransferred())))
                    .then(Commands.literal("fake").executes(ctx -> {
                        Player p = ctx.getSource().getPlayerOrThrow();
                        Location at = p.getLocation().getBlock().getLocation().add(0, 5, 0);
                        p.sendBlockChange(at, Material.GOLD_BLOCK.createBlockData());
                        return reply(ctx, "fake " + at.getBlockX() + " " + at.getBlockY() + " " + at.getBlockZ());
                    }))
                    .then(Commands.literal("select").executes(ctx -> reply(ctx, "select "
                            + Bukkit.selectEntities(Bukkit.getConsoleSender(), "@a").size())))
                    .then(Commands.literal("vanilla").executes(ctx -> reply(ctx, "vanilla "
                            + Bukkit.dispatchCommand(Bukkit.getConsoleSender(), "time set 1000"))))
                    .then(Commands.literal("ray").executes(ctx -> {
                        Player p = ctx.getSource().getPlayerOrThrow();
                        RayTraceResult hit = p.getWorld().rayTraceBlocks(p.getLocation().add(0, 0.5, 0),
                                new Vector(0, -1, 0), 8);
                        p.playSound(p.getLocation(), Sound.BLOCK_NOTE_BLOCK_PLING, 1, 1);
                        return reply(ctx, "ray " + (hit == null || hit.getHitBlock() == null ? "none"
                                : hit.getHitBlock().getType() + " " + hit.getHitBlockFace()));
                    }))
                    .then(Commands.literal("kick").then(Commands.argument("target", ArgumentTypes.player())
                            .executes(ctx -> {
                                Player target = ctx.getArgument("target", PlayerSelectorArgumentResolver.class)
                                        .resolve(ctx.getSource()).getFirst();
                                target.kick(Component.text("kicked by the paper test"));
                                return reply(ctx, "kicking " + target.getName());
                            })))
                    .then(Commands.literal("lastquit").executes(ctx -> reply(ctx, "lastquit " + lastQuit)))
                    .build(), "Paper test command", List.of("pt"));
            new BridgeDataChecks(this).register(commands);
        });
        registerCommand("pbasic", "Basic command", new BasicCommand() {
            @Override
            public void execute(CommandSourceStack source, String[] args) {
                source.getSender().sendMessage("pbasic " + String.join(",", args));
            }

            @Override
            public Collection<String> suggest(CommandSourceStack source, String[] args) {
                List<String> out = new ArrayList<>();
                String last = args.length == 0 ? "" : args[args.length - 1];
                for (String option : List.of("one", "two")) {
                    if (option.startsWith(last)) {
                        out.add(option);
                    }
                }
                return out;
            }
        });
        getLogger().info("MagnetitePaperTest enabled");
    }

    private static int reply(CommandContext<CommandSourceStack> ctx, String text) {
        ctx.getSource().getSender().sendMessage(text);
        return 1;
    }

    private String info() {
        return "info bootstrap=" + PaperTestBootstrap.ran
                + " lib=" + Greeter.greet("paper").replace(' ', '_')
                + " sees=" + sees("dev.magnetite.testplugin.MagnetiteTestPlugin")
                + " perm=" + (Bukkit.getPluginManager().getPermission("papertest.use") != null)
                + " legacy=" + (getPluginMeta() instanceof PluginDescriptionFile)
                + " chat=" + chatThread.replace(' ', '_');
    }

    private boolean sees(String name) {
        try {
            Class.forName(name, false, getClassLoader());
            return true;
        } catch (ClassNotFoundException e) {
            return false;
        }
    }

    private int workers(CommandContext<CommandSourceStack> ctx) throws CommandSyntaxException {
        CountDownLatch started = new CountDownLatch(1);
        CountDownLatch release = new CountDownLatch(1);
        BukkitTask task = Bukkit.getScheduler().runTaskAsynchronously(this, () -> {
            started.countDown();
            try {
                release.await(5, TimeUnit.SECONDS);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        });
        int mine = 0;
        try {
            if (started.await(5, TimeUnit.SECONDS)) {
                for (BukkitWorker worker : Bukkit.getScheduler().getActiveWorkers()) {
                    if (worker.getOwner() == this && worker.getTaskId() == task.getTaskId()) {
                        mine++;
                    }
                }
            }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        } finally {
            release.countDown();
        }
        return reply(ctx, "workers " + mine);
    }

    // Stores a cookie, then reads it back once the client answers.
    private int cookie(CommandContext<CommandSourceStack> ctx) throws CommandSyntaxException {
        Player p = ctx.getSource().getPlayerOrThrow();
        NamespacedKey key = new NamespacedKey(this, "test");
        p.storeCookie(key, new byte[] {1, 2, 3});
        p.retrieveCookie(key).whenComplete((value, error) -> p.sendMessage("cookie "
                + (error != null ? "failed " + error : value == null ? "missing"
                        : Arrays.toString(value).replace(" ", ""))));
        return 1;
    }

    /** Records the reason of the last quit. */
    @EventHandler
    public void onQuit(PlayerQuitEvent event) {
        lastQuit = event.getPlayer().getName() + " " + event.getReason();
    }

    /** Cancels or restyles test lines and records the chat thread. */
    @EventHandler
    public void onChat(AsyncChatEvent event) {
        chatThread = Thread.currentThread().getName();
        if (Bukkit.isPrimaryThread() || !event.isAsynchronous()) {
            getLogger().severe("THREAD VIOLATION in async chat on " + chatThread);
        }
        String text = PlainTextComponentSerializer.plainText().serialize(event.message());
        if (text.equals("paper cancel")) {
            event.setCancelled(true);
        } else if (text.startsWith("paper render")) {
            event.renderer((source, name, message, viewer) ->
                    Component.text("[P] ").append(name).append(Component.text(": ")).append(message));
        }
    }
}
