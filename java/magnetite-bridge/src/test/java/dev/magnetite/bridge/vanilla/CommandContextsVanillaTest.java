package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.mojang.brigadier.CommandDispatcher;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import com.mojang.brigadier.suggestion.Suggestion;
import dev.magnetite.bridge.command.MagnetiteCommands;
import java.lang.reflect.Field;
import java.util.List;
import net.minecraft.commands.CommandSource;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;
import net.minecraft.commands.arguments.blocks.BlockInput;
import net.minecraft.commands.arguments.blocks.BlockStateArgument;
import net.minecraft.network.chat.Component;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.dedicated.DedicatedServer;
import net.minecraft.server.permissions.PermissionSet;
import net.minecraft.world.flag.FeatureFlagSet;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.phys.Vec2;
import net.minecraft.world.phys.Vec3;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;

/** Runs a plugin command that takes an argument of Minecraft. */
@Tag("vanilla")
class CommandContextsVanillaTest {

    // Test classes may not name Minecraft types in their own methods.
    private static final class Made {

        private static final class Source extends CommandSourceStack {

            Source(MinecraftServer server) {
                super(CommandSource.NULL, Vec3.ZERO, Vec2.ZERO, null, PermissionSet.ALL_PERMISSIONS,
                        Component.literal("Console"), server);
            }

            @Override
            public FeatureFlagSet enabledFeatures() {
                return FeatureFlags.DEFAULT_FLAGS;
            }
        }

        static CommandSourceStack console() throws ReflectiveOperationException {
            DedicatedServer server = Players.allocate(DedicatedServer.class);
            Field data = MinecraftServer.class.getDeclaredField("data");
            data.setAccessible(true);
            data.set(server, new ServerData());
            return new Source(server);
        }
    }

    @Test
    void aBlockIsReadAndSuggested() throws ReflectiveOperationException, CommandSyntaxException {
        Block[] got = new Block[1];
        CommandDispatcher<CommandSourceStack> dispatcher = new CommandDispatcher<>();
        dispatcher.register(Commands.literal("mine").then(Commands.argument("block", BlockStateArgument.block())
                .executes(context -> {
                    got[0] = context.getArgument("block", BlockInput.class).getState().getBlock();
                    return 1;
                })));
        CommandSourceStack console = Made.console();
        dispatcher.execute("mine minecraft:diamond_ore", console);
        assertSame(Blocks.DIAMOND_ORE, got[0]);
        List<String> offered = MagnetiteCommands.suggest(dispatcher, console, "mine diamond_o").getList().stream()
                .map(Suggestion::getText).toList();
        assertTrue(offered.contains("minecraft:diamond_ore"), offered.toString());
    }
}
