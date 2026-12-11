package dev.magnetite.papertest;

import io.papermc.paper.command.brigadier.Commands;
import io.papermc.paper.plugin.bootstrap.BootstrapContext;
import io.papermc.paper.plugin.bootstrap.PluginBootstrap;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEvents;
import org.bukkit.Bukkit;

/** Records that the bootstrap ran and registers a command from the bootstrap context. */
public final class PaperTestBootstrap implements PluginBootstrap {

    static volatile boolean ran;
    static volatile String name = "";

    /** Creates the bootstrapper. The server calls this. */
    public PaperTestBootstrap() {
    }

    @Override
    public void bootstrap(BootstrapContext context) {
        ran = true;
        name = context.getConfiguration().getName();
        context.getLifecycleManager().registerEventHandler(LifecycleEvents.COMMANDS, event ->
                event.registrar().register(Commands.literal("pboot")
                        .executes(ctx -> {
                            ctx.getSource().getSender().sendMessage("pboot ok " + name + " primary="
                                    + Bukkit.isPrimaryThread());
                            return 1;
                        })
                        .build(), "Command registered by the bootstrapper"));
    }
}
