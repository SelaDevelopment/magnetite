package dev.magnetite.bridge.vanilla;

import com.mojang.brigadier.CommandDispatcher;
import com.mojang.brigadier.builder.LiteralArgumentBuilder;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import com.mojang.brigadier.suggestion.Suggestion;
import com.mojang.brigadier.tree.LiteralCommandNode;
import java.util.List;
import net.minecraft.commands.CommandSource;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;
import net.minecraft.commands.ParseBox;
import net.minecraft.commands.SuggestionBox;
import net.minecraft.network.chat.ComponentUtils;
import net.minecraft.server.level.ServerPlayer;
import org.bukkit.Bukkit;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;

/** The commands of the server for plugins that use Minecraft's own command classes. */
public final class LiveCommands extends Commands {

    private static final String PREFIX = "minecraft";

    /** The commands plugins add. */
    private static final class Added extends CommandDispatcher<CommandSourceStack> {

        @Override
        public LiteralCommandNode<CommandSourceStack> register(LiteralArgumentBuilder<CommandSourceStack> command) {
            LiteralCommandNode<CommandSourceStack> node = super.register(command);
            Bukkit.getCommandMap().register(PREFIX, new NodeCommand(this, node));
            return node;
        }
    }

    /** Runs a command a plugin added under its name. */
    private static final class NodeCommand extends Command {

        private final CommandDispatcher<CommandSourceStack> dispatcher;
        private final LiteralCommandNode<CommandSourceStack> node;

        NodeCommand(CommandDispatcher<CommandSourceStack> dispatcher, LiteralCommandNode<CommandSourceStack> node) {
            super(node.getLiteral());
            this.dispatcher = dispatcher;
            this.node = node;
        }

        private String line(String[] args) {
            return args.length == 0 ? getName() : getName() + " " + String.join(" ", args);
        }

        @Override
        public boolean testPermissionSilent(CommandSender target) {
            return node.canUse(SenderSource.stack(target));
        }

        @Override
        public boolean execute(CommandSender sender, String label, String[] args) {
            CommandSourceStack source = SenderSource.stack(sender);
            try {
                dispatcher.execute(line(args), source);
            } catch (CommandSyntaxException e) {
                source.sendFailure(ComponentUtils.fromMessage(e.getRawMessage()));
            }
            return true;
        }

        @Override
        public List<String> tabComplete(CommandSender sender, String alias, String[] args) {
            return dispatcher.getCompletionSuggestions(dispatcher.parse(line(args), SenderSource.stack(sender)))
                    .join().getList().stream().map(Suggestion::getText).toList();
        }
    }

    // Never runs.
    private LiveCommands() {
        super(dispatcher -> { });
        throw new IllegalStateException();
    }

    /** Makes the commands of the server. */
    public static Commands make() {
        LiveCommands made = Players.allocate(LiveCommands.class);
        CommandMembers.upstream(made, new Added());
        return made;
    }

    /** Returns the Bukkit sender of a command source. */
    public static CommandSender sender(CommandSourceStack stack) {
        CommandSource source = CommandMembers.source(stack);
        if (source instanceof SenderSource own) {
            return own.sender();
        }
        return stack.getEntity() == null ? Bukkit.getConsoleSender() : LiveEntity.bukkit(stack.getEntity());
    }

    @Override
    public void performPrefixedCommand(CommandSourceStack source, String command) {
        Bukkit.dispatchCommand(sender(source), trimOptionalPrefix(command));
    }

    @Override
    public void sendCommands(ServerPlayer player) {
        player.getBukkitEntity().updateCommands();
    }

    @Override
    public ParseBox parseBox() {
        return ParseBox.fromFullTree(CommandMembers.upstream(this));
    }

    @Override
    public SuggestionBox suggestionBox() {
        return SuggestionBox.fromFullTree(CommandMembers.upstream(this));
    }
}
