package dev.magnetite.testplugin;

import java.lang.reflect.Field;
import java.util.List;
import org.bukkit.Bukkit;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Player;

/** Walks from the player to its Netty channel and from the server to its listener. */
final class NmsChecks {

    private NmsChecks() {
    }

    /** Runs the checks. */
    static void run(CommandSender sender, String[] args) {
        if (!(sender instanceof Player p)) {
            sender.sendMessage("nms needs a player");
            return;
        }
        for (int i = 1; i < args.length; i++) {
            sender.sendMessage("nms enabled " + args[i] + " " + Bukkit.getPluginManager().isPluginEnabled(args[i]));
        }
        try {
            Object handle = p.getClass().getMethod("getHandle").invoke(p);
            sender.sendMessage("nms handle " + handle.getClass().getName());
            Object game = field(handle, "connection");
            Object connection = field(game, "connection");
            sender.sendMessage("nms connection " + connection.getClass().getName());
            Object channel = field(connection, "channel");
            if (channel == null) {
                sender.sendMessage("nms channel none");
            } else {
                Class<?> type = Class.forName("io.netty.channel.Channel");
                Object pipeline = type.getMethod("pipeline").invoke(channel);
                List<?> names = (List<?>) pipeline.getClass().getMethod("names").invoke(pipeline);
                sender.sendMessage("nms pipeline " + String.join(",", names.stream().map(String::valueOf).toList()));
            }
            Class<?> serverType = Class.forName("net.minecraft.server.MinecraftServer");
            Object server = serverType.getMethod("getServer").invoke(null);
            Object listener = serverType.getMethod("getConnection").invoke(server);
            List<?> connections = (List<?>) listener.getClass().getMethod("getConnections").invoke(listener);
            sender.sendMessage("nms listed " + connections.contains(connection));
        } catch (ReflectiveOperationException | RuntimeException e) {
            sender.sendMessage("nms failed " + e);
        }
        sender.sendMessage("nms done");
    }

    // Reads a field by name from the class of the object or one of its superclasses.
    private static Object field(Object owner, String name) throws ReflectiveOperationException {
        for (Class<?> c = owner.getClass(); c != null; c = c.getSuperclass()) {
            try {
                Field f = c.getDeclaredField(name);
                f.setAccessible(true);
                return f.get(owner);
            } catch (NoSuchFieldException e) {
                // Look further up.
            }
        }
        throw new NoSuchFieldException(name + " on " + owner.getClass().getName());
    }
}
