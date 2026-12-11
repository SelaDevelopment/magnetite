package dev.magnetite.oracle.tools;

import com.mojang.brigadier.tree.CommandNode;
import com.mojang.brigadier.tree.RootCommandNode;
import dev.magnetite.extractor.VanillaContext;
import io.netty.buffer.Unpooled;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.Map;
import net.minecraft.commands.CommandBuildContext;
import net.minecraft.commands.CommandSource;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.game.ClientboundCommandsPacket;
import net.minecraft.server.permissions.LevelBasedPermissionSet;
import net.minecraft.server.permissions.PermissionLevel;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.phys.Vec2;
import net.minecraft.world.phys.Vec3;

/** Writes the dedicated server command tree packet body for each permission level. */
public final class CommandTrees {
    private CommandTrees() {}

    /** Entry point. */
    public static void run(String[] args) throws Exception {
        Path out = Path.of(args[0]);
        Files.createDirectories(out);
        try (VanillaContext ctx = VanillaContext.load()) {
            var access = ctx.registries().compositeAccess();
            Commands commands = new Commands(Commands.CommandSelection.DEDICATED,
                    CommandBuildContext.simple(access, FeatureFlags.DEFAULT_FLAGS));
            Field field = Commands.class.getDeclaredField("COMMAND_NODE_INSPECTOR");
            field.setAccessible(true);
            @SuppressWarnings("unchecked")
            var inspector = (ClientboundCommandsPacket.NodeInspector<CommandSourceStack>) field.get(null);
            for (PermissionLevel level : PermissionLevel.values()) {
                CommandSourceStack source = new CommandSourceStack(CommandSource.NULL, Vec3.ZERO, Vec2.ZERO, null,
                        LevelBasedPermissionSet.forLevel(level), Component.literal("Magnetite"), null);
                RootCommandNode<CommandSourceStack> root = new RootCommandNode<>();
                Map<CommandNode<CommandSourceStack>, CommandNode<CommandSourceStack>> converted = new HashMap<>();
                converted.put(commands.getDispatcher().getRoot(), root);
                fill(commands.getDispatcher().getRoot(), root, source, converted);
                FriendlyByteBuf buf = new FriendlyByteBuf(Unpooled.buffer());
                ClientboundCommandsPacket.STREAM_CODEC.encode(buf, new ClientboundCommandsPacket(root, inspector));
                byte[] bytes = new byte[buf.readableBytes()];
                buf.readBytes(bytes);
                Path file = out.resolve("level_" + level.id() + ".bin");
                Files.write(file, bytes);
                DumpUtil.log("wrote " + file + " with " + root.getChildren().size() + " commands");
            }
        }
    }

    // Same filtering as vanilla when it sends commands to a player.
    private static void fill(CommandNode<CommandSourceStack> source, CommandNode<CommandSourceStack> target,
            CommandSourceStack filter, Map<CommandNode<CommandSourceStack>, CommandNode<CommandSourceStack>> converted) {
        for (CommandNode<CommandSourceStack> child : source.getChildren()) {
            if (child.canUse(filter)) {
                var builder = child.createBuilder();
                if (builder.getRedirect() != null) {
                    builder.redirect(converted.get(builder.getRedirect()));
                }
                CommandNode<CommandSourceStack> node = builder.build();
                converted.put(child, node);
                target.addChild(node);
                if (!child.getChildren().isEmpty()) {
                    fill(child, node, filter, converted);
                }
            }
        }
    }
}
