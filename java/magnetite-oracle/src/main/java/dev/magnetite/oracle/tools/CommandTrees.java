package dev.magnetite.oracle.tools;

import com.mojang.brigadier.CommandDispatcher;
import com.mojang.brigadier.tree.CommandNode;
import com.mojang.brigadier.tree.RootCommandNode;
import dev.magnetite.extractor.VanillaContext;
import io.netty.buffer.Unpooled;
import java.lang.reflect.Field;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.Map;
import net.minecraft.commands.CommandBox;
import net.minecraft.commands.CommandBuildContext;
import net.minecraft.commands.Commands;
import net.minecraft.commands.SuggestionBox;
import net.minecraft.commands.suggestions.SuggestionContext;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.protocol.game.ClientboundCommandsPacket;
import net.minecraft.server.permissions.LevelBasedPermissionSet;
import net.minecraft.server.permissions.PermissionLevel;
import net.minecraft.server.permissions.PermissionSet;
import net.minecraft.server.permissions.PermissionSetSupplier;
import net.minecraft.world.flag.FeatureFlags;

/** Writes the dedicated server command tree packet body for each permission level. */
public final class CommandTrees {
    private CommandTrees() {}

    /** Entry point. */
    @SuppressWarnings("unchecked")
    public static void run(String[] args) throws Exception {
        Path out = Path.of(args[0]);
        Files.createDirectories(out);
        try (VanillaContext _ = VanillaContext.load()) {
            Commands commands = Commands.createVanilla(Commands.CommandSelection.DEDICATED,
                    CommandBuildContext.simple(FeatureFlags.DEFAULT_FLAGS));
            // Vanilla sends players the suggestion tree, not the full command tree.
            SuggestionBox box = commands.suggestionBox();
            Field dispatcherField = CommandBox.class.getDeclaredField("dispatcher");
            dispatcherField.setAccessible(true);
            var dispatcher = (CommandDispatcher<SuggestionContext>) dispatcherField.get(box);
            Field field = SuggestionBox.class.getDeclaredField("COMMAND_NODE_INSPECTOR");
            field.setAccessible(true);
            var inspector = (ClientboundCommandsPacket.NodeInspector<PermissionSetSupplier>) field.get(null);
            for (PermissionLevel level : PermissionLevel.values()) {
                SuggestionContext source = permissionsOnly(LevelBasedPermissionSet.forLevel(level));
                RootCommandNode<SuggestionContext> root = new RootCommandNode<>();
                Map<CommandNode<SuggestionContext>, CommandNode<SuggestionContext>> converted = new HashMap<>();
                converted.put(dispatcher.getRoot(), root);
                fill(dispatcher.getRoot(), root, source, converted);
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

    // Node requirements only read the permission set, so the rest of the context can stay empty.
    private static SuggestionContext permissionsOnly(PermissionSet permissions) {
        return (SuggestionContext) Proxy.newProxyInstance(CommandTrees.class.getClassLoader(), new Class<?>[] {SuggestionContext.class},
            (proxy, method, a) -> {
                if (method.getName().equals("permissions")) {
                    return permissions;
                }
                throw new UnsupportedOperationException("suggestion context " + method.getName());
            });
    }

    // Same filtering as vanilla when it sends commands to a player.
    private static void fill(CommandNode<SuggestionContext> source, CommandNode<SuggestionContext> target,
            SuggestionContext filter, Map<CommandNode<SuggestionContext>, CommandNode<SuggestionContext>> converted) {
        for (CommandNode<SuggestionContext> child : source.getChildren()) {
            if (child.canUse(filter)) {
                var builder = child.createBuilder();
                if (builder.getRedirect() != null) {
                    builder.redirect(converted.get(builder.getRedirect()));
                }
                CommandNode<SuggestionContext> node = builder.build();
                converted.put(child, node);
                target.addChild(node);
                if (!child.getChildren().isEmpty()) {
                    fill(child, node, filter, converted);
                }
            }
        }
    }
}
