package dev.magnetite.bridge.command;

import com.destroystokyo.paper.brigadier.BukkitBrigadierCommand;
import com.mojang.brigadier.arguments.StringArgumentType;
import com.mojang.brigadier.builder.LiteralArgumentBuilder;
import com.mojang.brigadier.builder.RequiredArgumentBuilder;
import com.mojang.brigadier.context.CommandContext;
import com.mojang.brigadier.suggestion.Suggestions;
import com.mojang.brigadier.suggestion.SuggestionsBuilder;
import com.mojang.brigadier.tree.ArgumentCommandNode;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import org.bukkit.command.Command;
import org.bukkit.command.CommandMap;

/** Runs a Bukkit command from Brigadier nodes. */
@SuppressWarnings("removal")
record BukkitNode(CommandMap map, Command command) implements BukkitBrigadierCommand<SourceStack> {

    /** The node with the text after the label. */
    ArgumentCommandNode<SourceStack, String> arguments() {
        return RequiredArgumentBuilder.<SourceStack, String>argument("args", StringArgumentType.greedyString())
                .suggests(this).executes(this).build();
    }

    /** The node of a label without children. */
    LiteralArgumentBuilder<SourceStack> literal(String label) {
        return LiteralArgumentBuilder.<SourceStack>literal(label).requires(this).executes(this);
    }

    @Override
    public int run(CommandContext<SourceStack> context) {
        return map.dispatch(context.getSource().sender(), context.getInput()) ? 1 : 0;
    }

    @Override
    public boolean test(SourceStack source) {
        return command.testPermissionSilent(source.sender());
    }

    @Override
    public CompletableFuture<Suggestions> getSuggestions(CommandContext<SourceStack> context,
            SuggestionsBuilder builder) {
        List<String> found = map.tabComplete(context.getSource().sender(), builder.getInput());
        SuggestionsBuilder word = builder.createOffset(builder.getInput().lastIndexOf(' ') + 1);
        if (found != null) {
            found.forEach(word::suggest);
        }
        return word.buildFuture();
    }
}
