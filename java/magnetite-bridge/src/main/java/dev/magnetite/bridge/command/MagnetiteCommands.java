package dev.magnetite.bridge.command;

import static com.mojang.brigadier.Command.SINGLE_SUCCESS;

import com.destroystokyo.paper.event.brigadier.CommandRegisteredEvent;
import com.destroystokyo.paper.exception.ServerCommandException;
import com.mojang.brigadier.CommandDispatcher;
import com.mojang.brigadier.ParseResults;
import com.mojang.brigadier.arguments.StringArgumentType;
import com.mojang.brigadier.builder.ArgumentBuilder;
import com.mojang.brigadier.builder.LiteralArgumentBuilder;
import com.mojang.brigadier.context.ContextChain;
import com.mojang.brigadier.context.StringRange;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import com.mojang.brigadier.suggestion.Suggestion;
import com.mojang.brigadier.suggestion.Suggestions;
import com.mojang.brigadier.suggestion.SuggestionsBuilder;
import com.mojang.brigadier.tree.ArgumentCommandNode;
import com.mojang.brigadier.tree.CommandNode;
import com.mojang.brigadier.tree.LiteralCommandNode;
import com.mojang.brigadier.tree.RootCommandNode;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.lifecycle.Lifecycle;
import dev.magnetite.bridge.server.Faults;
import dev.magnetite.bridge.server.ServerHooks;
import io.papermc.paper.command.brigadier.BasicCommand;
import io.papermc.paper.command.brigadier.CommandRegistrationFlag;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import io.papermc.paper.command.brigadier.Commands;
import io.papermc.paper.plugin.bootstrap.BootstrapContext;
import io.papermc.paper.plugin.configuration.PluginMeta;
import io.papermc.paper.plugin.lifecycle.event.LifecycleEventOwner;
import io.papermc.paper.plugin.lifecycle.event.registrar.ReloadableRegistrarEvent;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEvents;
import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.IdentityHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.TimeUnit;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.ClickEvent;
import net.kyori.adventure.text.event.HoverEvent;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.TextDecoration;
import org.bukkit.Bukkit;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.command.SimpleCommandMap;
import org.bukkit.event.command.UnknownCommandEvent;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** The Paper Brigadier registrar. */
public final class MagnetiteCommands implements Commands {

    private static final Field[] CHILD_MAPS = childMaps();

    private final CommandDispatcher<CommandSourceStack> dispatcher = new CommandDispatcher<>();
    private final SimpleCommandMap map;
    private final Logger logger;
    // Root nodes registered through this registrar.
    private final Map<CommandNode<CommandSourceStack>, PluginMeta> owned = new IdentityHashMap<>();
    private final Map<String, String> descriptions = new HashMap<>();
    // Bukkit commands whose event ran by label.
    private final Map<String, Command> announced = new HashMap<>();
    // Labels of Bukkit commands that listeners keep from the client.
    private final Set<String> hidden = new HashSet<>();
    // Encoded nodes by player until their list is finished.
    private final Map<Integer, byte[]> changed = new HashMap<>();
    // Labels of Bukkit commands with nodes from a listener. Raw ones only show them to the client.
    private final Map<String, Boolean> shaped = new HashMap<>();
    private volatile @Nullable Asker asker;
    private volatile @Nullable PluginMeta current;
    private volatile boolean valid;
    // Fingerprint of the commands in the last server wide tree sent to Rust.
    private int serverTreePrint;

    /** The source of a sender in one tick. */
    private record Asker(CommandSender sender, int tick, SourceStack source) {
    }

    /** Creates the registrar. */
    public MagnetiteCommands(SimpleCommandMap map, Logger logger) {
        this.map = map;
        this.logger = logger;
        BuiltInErrors.install();
    }

    private static Field[] childMaps() {
        try {
            Field[] fields = {
                CommandNode.class.getDeclaredField("children"),
                CommandNode.class.getDeclaredField("literals"),
                CommandNode.class.getDeclaredField("arguments"),
            };
            for (Field f : fields) {
                f.setAccessible(true);
            }
            return fields;
        } catch (ReflectiveOperationException | RuntimeException e) {
            throw new IllegalStateException("Unsupported Brigadier version", e);
        }
    }

    // Lifecycle

    /** Fires LifecycleEvents COMMANDS to one owner kind. */
    public void fire(Class<?> ownerType, ReloadableRegistrarEvent.Cause cause) {
        valid = true;
        try {
            Lifecycle.fireRegistrar(LifecycleEvents.COMMANDS, this, ownerType, cause, this::context);
        } finally {
            valid = false;
            current = null;
        }
        syncRoots();
    }

    /** Drops every Brigadier command and fires COMMANDS again with the reload cause. */
    public void reload() {
        clear();
        fire(BootstrapContext.class, ReloadableRegistrarEvent.Cause.RELOAD);
        fire(Plugin.class, ReloadableRegistrarEvent.Cause.RELOAD);
    }

    /** Drops every Brigadier command and its label in the command map. */
    public synchronized void clear() {
        map.getKnownCommands().values().removeIf(c -> c instanceof BrigadierCommand);
        for (CommandNode<CommandSourceStack> node : List.copyOf(dispatcher.getRoot().getChildren())) {
            remove(node.getName());
        }
        owned.clear();
        descriptions.clear();
        announced.clear();
        hidden.clear();
    }

    private void context(@Nullable LifecycleEventOwner owner) {
        if (owner == null) {
            // Nodes a handler put straight into the dispatcher become commands of its owner.
            syncRoots();
        }
        current = owner == null ? null : owner.getPluginMeta();
    }

    private void checkValid() {
        if (!valid) {
            throw new IllegalStateException("Cannot use the commands registrar outside of LifecycleEvents.COMMANDS");
        }
    }

    // Commands

    @Override
    public CommandDispatcher<CommandSourceStack> getDispatcher() {
        checkValid();
        return dispatcher;
    }

    @Override
    public Set<String> register(LiteralCommandNode<CommandSourceStack> node, @Nullable String description,
            Collection<String> aliases) {
        return register(owner(), node, description, aliases);
    }

    @Override
    public Set<String> register(PluginMeta pluginMeta, LiteralCommandNode<CommandSourceStack> node,
            @Nullable String description, Collection<String> aliases) {
        return registerWithFlags(pluginMeta, node, description, aliases, Set.of());
    }

    // Every label holds the whole command so plugins find their words in the parsed input.
    @Override
    @SuppressWarnings("deprecation")
    public Set<String> registerWithFlags(PluginMeta pluginMeta, LiteralCommandNode<CommandSourceStack> node,
            @Nullable String description, Collection<String> aliases, Set<CommandRegistrationFlag> flags) {
        checkValid();
        String namespace = pluginMeta.namespace();
        LiteralCommandNode<CommandSourceStack> main = copy(namespace + ":" + node.getLiteral(), node);
        Set<String> labels = new LinkedHashSet<>();
        if (add(main, pluginMeta, description, true)) {
            labels.add(main.getLiteral());
        }
        if (add(node, pluginMeta, description, true)) {
            labels.add(node.getLiteral());
        }
        for (String alias : aliases) {
            if (add(copy(alias, node), pluginMeta, description, false)) {
                labels.add(alias);
            }
            String namespaced = namespace + ":" + alias;
            if (add(copy(namespaced, node), pluginMeta, description, false)) {
                labels.add(namespaced);
            }
        }
        return labels.isEmpty() ? Set.of() : Collections.unmodifiableSet(labels);
    }

    @Override
    public Set<String> register(String label, @Nullable String description, Collection<String> aliases,
            BasicCommand basicCommand) {
        return register(owner(), label, description, aliases, basicCommand);
    }

    @Override
    public Set<String> register(PluginMeta pluginMeta, String label, @Nullable String description,
            Collection<String> aliases, BasicCommand basicCommand) {
        LiteralArgumentBuilder<CommandSourceStack> builder = Commands.literal(label)
                .requires(stack -> basicCommand.canUse(stack.getSender()))
                .then(Commands.argument("args", StringArgumentType.greedyString())
                        .suggests((context, suggestions) -> {
                            List<String> args = new ArrayList<>(List.of(split(suggestions.getRemaining())));
                            if (suggestions.getRemaining().endsWith(" ")) {
                                args.add("");
                            }
                            SuggestionsBuilder offset = suggestions.createOffset(
                                    suggestions.getInput().lastIndexOf(' ') + 1);
                            for (String s : basicCommand.suggest(context.getSource(), args.toArray(new String[0]))) {
                                offset.suggest(s);
                            }
                            return offset.buildFuture();
                        })
                        .executes(context -> {
                            basicCommand.execute(context.getSource(), split(context.getArgument("args", String.class)));
                            return SINGLE_SUCCESS;
                        }))
                .executes(context -> {
                    basicCommand.execute(context.getSource(), new String[0]);
                    return SINGLE_SUCCESS;
                });
        return register(pluginMeta, builder.build(), description, aliases);
    }

    private PluginMeta owner() {
        PluginMeta meta = current;
        if (meta == null) {
            throw new IllegalStateException("No plugin is registering commands right now");
        }
        return meta;
    }

    private static String[] split(String text) {
        List<String> out = new ArrayList<>();
        for (String part : text.split("\\s+")) {
            if (!part.isEmpty()) {
                out.add(part);
            }
        }
        return out.toArray(new String[0]);
    }

    private static LiteralCommandNode<CommandSourceStack> copy(String literal, LiteralCommandNode<CommandSourceStack> node) {
        LiteralCommandNode<CommandSourceStack> out = new LiteralCommandNode<>(literal, node.getCommand(),
                node.getRequirement(), node.getRedirect(), node.getRedirectModifier(), node.isFork());
        for (CommandNode<CommandSourceStack> child : node.getChildren()) {
            out.addChild(child);
        }
        return out;
    }

    private synchronized boolean add(LiteralCommandNode<CommandSourceStack> node, PluginMeta owner,
            @Nullable String description, boolean override) {
        String label = node.getLiteral();
        CommandNode<CommandSourceStack> existing = dispatcher.getRoot().getChild(label);
        Command bukkit = VanillaCommand.notVanilla(map.getKnownCommands().get(label));
        boolean taken = (existing != null && owned.containsKey(existing))
                || (bukkit != null && !(bukkit instanceof BrigadierCommand));
        if (taken && !override) {
            return false;
        }
        if (existing != null) {
            remove(label);
        }
        dispatcher.getRoot().addChild(node);
        owned.put(node, owner);
        if (description != null) {
            descriptions.put(label, description);
        }
        install(label, owner);
        return true;
    }

    private void remove(String label) {
        shaped.remove(label);
        CommandNode<CommandSourceStack> old = dispatcher.getRoot().getChild(label);
        if (old != null) {
            owned.remove(old);
        }
        for (Field field : CHILD_MAPS) {
            try {
                ((Map<?, ?>) field.get(dispatcher.getRoot())).remove(label);
            } catch (IllegalAccessException e) {
                throw new IllegalStateException(e);
            }
        }
    }

    private void install(String label, @Nullable PluginMeta owner) {
        BrigadierCommand command = new BrigadierCommand(this, label, owner, descriptions.get(label));
        map.getKnownCommands().put(label, command);
        command.register(map);
    }

    // Wraps root nodes that plugins put straight into the dispatcher.
    private synchronized void syncRoots() {
        Map<String, Command> known = map.getKnownCommands();
        for (CommandNode<CommandSourceStack> node : dispatcher.getRoot().getChildren()) {
            String label = node.getName();
            if (!(known.get(label) instanceof BrigadierCommand) && !shaped.containsKey(label)) {
                PluginMeta owner = owned.get(node);
                if (owner == null && current != null) {
                    owner = current;
                    owned.put(node, owner);
                }
                install(label, owner);
            }
        }
    }

    // Bukkit commands

    /** Fires the registered event for Bukkit commands that are new. */
    @SuppressWarnings("deprecation")
    public synchronized void announce() {
        if (CommandRegisteredEvent.getHandlerList().getRegisteredListeners().length == 0) {
            return;
        }
        for (Map.Entry<String, Command> entry : new HashMap<>(map.getKnownCommands()).entrySet()) {
            Command command = entry.getValue();
            if (!(command instanceof BrigadierCommand) && !(command instanceof VanillaCommand) && announced.put(entry.getKey(), command) != command) {
                announce(entry.getKey(), command);
            }
        }
        syncRoots();
    }

    @SuppressWarnings({"deprecation", "unchecked", "rawtypes"})
    private void announce(String label, Command command) {
        hidden.remove(label);
        if (shaped.containsKey(label)) {
            remove(label);
        }
        BukkitNode bukkit = new BukkitNode(map, command);
        ArgumentCommandNode<SourceStack, String> args = bukkit.arguments();
        LiteralCommandNode<SourceStack> usual = bukkit.literal(label).then(args).build();
        CommandRegisteredEvent<SourceStack> event = new CommandRegisteredEvent<>(label, bukkit, command,
                (RootCommandNode) dispatcher.getRoot(), usual, args);
        if (!event.callEvent()) {
            hidden.add(label);
            return;
        }
        LiteralCommandNode<SourceStack> chosen = event.getLiteral();
        if (chosen == usual && chosen.getChildren().size() == 1 && args.getChildren().isEmpty()) {
            return;
        }
        LiteralCommandNode<CommandSourceStack> node = (LiteralCommandNode) chosen;
        dispatcher.getRoot().addChild(node.getLiteral().equals(label) ? node : copy(label, node));
        shaped.put(label, event.isRawCommand());
    }

    /** Tells whether a listener keeps a Bukkit command from the client. */
    public synchronized boolean hides(String label) {
        return hidden.contains(label);
    }

    /** Tells whether the dispatcher has the nodes of a command. */
    public synchronized boolean hasNodes(String label, @Nullable Command command) {
        return command instanceof BrigadierCommand
                || command != null && shaped.containsKey(label) && announced.get(label) == command;
    }

    /** The literal a command runs with in the dispatcher. Null when the command map runs it. */
    public synchronized @Nullable String literal(String label, @Nullable Command command) {
        if (command instanceof BrigadierCommand) {
            return command.getName();
        }
        return hasNodes(label, command) && !shaped.get(label) ? label : null;
    }

    // The client tree

    /** Sends Rust the Brigadier nodes a player may use so the client gets real argument nodes. */
    public void sendTree(int playerId, CommandSender sender, Collection<String> labels) {
        if (!HostCall.available()) {
            return;
        }
        byte[] nodes;
        synchronized (this) {
            nodes = CommandTree.encode(dispatcher.getRoot(), labels, SourceStack.of(sender));
        }
        HostCall.call(HostCall.COMMAND_TREE, 0, new Wire.Writer().i32(playerId).i32(0).bytes(nodes).toBytes());
        sendServerTree();
    }

    /** Keeps the nodes of these root labels from a root that listeners may have changed. */
    public synchronized void sendTree(int playerId, RootCommandNode<CommandSourceStack> root,
            Collection<String> labels) {
        changed.put(playerId, CommandTree.encode(root, labels, null));
    }

    /** Sends Rust a whole command list with the nodes kept for the player. */
    public void finish(int playerId, String list) {
        byte[] nodes;
        synchronized (this) {
            nodes = changed.remove(playerId);
        }
        if (nodes == null || !HostCall.available()) {
            return;
        }
        String[] lines = list.split("\n");
        Wire.Writer w = new Wire.Writer().i32(playerId).i32(lines.length);
        for (String line : lines) {
            w.text(line);
        }
        HostCall.call(HostCall.COMMAND_TREE, 0, w.bytes(nodes).toBytes());
        sendServerTree();
    }

    /** Builds the root that the send commands event hands to listeners. */
    public synchronized RootCommandNode<CommandSourceStack> eventRoot(CommandSender sender, Collection<String> labels,
            Map<String, CommandNode<CommandSourceStack>> placed) {
        RootCommandNode<CommandSourceStack> root = new RootCommandNode<>();
        CommandSourceStack source = SourceStack.of(sender);
        Map<CommandNode<CommandSourceStack>, CommandNode<CommandSourceStack>> copies = new IdentityHashMap<>();
        copies.put(dispatcher.getRoot(), root);
        Map<String, Command> known = map.getKnownCommands();
        for (String label : labels) {
            Command command = VanillaCommand.notVanilla(known.get(label));
            CommandNode<CommandSourceStack> node;
            if (hasNodes(label, command)) {
                CommandNode<CommandSourceStack> real = dispatcher.getRoot().getChild(label);
                if (!(real instanceof LiteralCommandNode<CommandSourceStack>) || !usable(real, source)) {
                    continue;
                }
                node = copy(real, source, copies);
            } else if (command != null) {
                node = Commands.literal(label)
                        .executes(context -> 1)
                        .then(Commands.argument("args", StringArgumentType.greedyString())
                                .suggests((context, builder) -> builder.buildFuture())
                                .executes(context -> 1))
                        .build();
            } else {
                node = Commands.literal(label).executes(context -> 1).build();
            }
            root.addChild(node);
            placed.put(label, node);
        }
        return root;
    }

    /** Tells whether a node is still the greedy Bukkit form eventRoot made for a label. */
    public static boolean greedyForm(CommandNode<CommandSourceStack> node) {
        Collection<CommandNode<CommandSourceStack>> children = node.getChildren();
        return children.size() == 1 && node.getChild("args") != null && node.getChild("args").getChildren().isEmpty();
    }

    // Copies a node and the children the source may use.
    private CommandNode<CommandSourceStack> copy(CommandNode<CommandSourceStack> node, CommandSourceStack source,
            Map<CommandNode<CommandSourceStack>, CommandNode<CommandSourceStack>> copies) {
        CommandNode<CommandSourceStack> known = copies.get(node);
        if (known != null) {
            return known;
        }
        ArgumentBuilder<CommandSourceStack, ?> builder = node.createBuilder();
        CommandNode<CommandSourceStack> redirect = builder.getRedirect();
        if (redirect != null && redirect != node) {
            // The target is copied too.
            builder.redirect(copies.containsKey(redirect) ? copies.get(redirect) : copy(redirect, source, copies));
        }
        CommandNode<CommandSourceStack> out = builder.build();
        copies.put(node, out);
        for (CommandNode<CommandSourceStack> child : node.getChildren()) {
            if (usable(child, source)) {
                out.addChild(copy(child, source, copies));
            }
        }
        return out;
    }

    private boolean usable(CommandNode<CommandSourceStack> node, CommandSourceStack source) {
        try {
            return node.canUse(source);
        } catch (RuntimeException e) {
            logger.log(Level.WARNING, "Requirement of " + node.getName() + " failed", e);
            return false;
        }
    }

    // Every command with no requirement checks.
    private void sendServerTree() {
        List<String> bukkit = new ArrayList<>();
        List<String> brigadier = new ArrayList<>();
        for (Map.Entry<String, Command> e : map.getKnownCommands().entrySet()) {
            if (e.getValue() instanceof VanillaCommand) {
                continue;
            }
            (hasNodes(e.getKey(), e.getValue()) ? brigadier : bukkit).add(e.getKey());
        }
        byte[] nodes;
        synchronized (this) {
            int print = bukkit.hashCode() * 31 + brigadier.hashCode();
            for (CommandNode<CommandSourceStack> n : dispatcher.getRoot().getChildren()) {
                print = print * 31 + System.identityHashCode(n);
            }
            if (print == serverTreePrint) {
                return;
            }
            serverTreePrint = print;
            nodes = CommandTree.encode(dispatcher.getRoot(), brigadier, null);
        }
        Wire.Writer w = new Wire.Writer().i32(-1).i32(bukkit.size());
        for (String label : bukkit) {
            w.text(label);
        }
        HostCall.call(HostCall.COMMAND_TREE, 0, w.bytes(nodes).toBytes());
    }

    // Running

    /** Tells whether a sender may use a root label. */
    boolean canUse(String label, CommandSender sender) {
        CommandNode<CommandSourceStack> node = dispatcher.getRoot().getChild(label);
        try {
            return node != null && node.canUse(asker(sender));
        } catch (RuntimeException e) {
            logger.log(Level.WARNING, "Requirement of /" + label + " failed", e);
            return false;
        }
    }

    // The command list of a player asks for every label in a row.
    private SourceStack asker(CommandSender sender) {
        Asker last = asker;
        int tick = Bukkit.getCurrentTick();
        if (last == null || last.sender != sender || last.tick != tick) {
            last = new Asker(sender, tick, SourceStack.of(sender));
            asker = last;
        }
        return last.source;
    }

    /** Runs a command line. */
    public int run(CommandSender sender, String line) {
        SourceStack source = SourceStack.of(sender);
        ParseResults<CommandSourceStack> parse = dispatcher.parse(line, source);
        ContextChain<CommandSourceStack> chain;
        try {
            CommandSyntaxException error = parseError(parse);
            if (error != null) {
                throw error;
            }
            chain = ContextChain.tryFlatten(parse.getContext().build(line)).orElseThrow(
                    () -> CommandSyntaxException.BUILT_IN_EXCEPTIONS.dispatcherUnknownCommand()
                            .createWithContext(parse.getReader()));
        } catch (CommandSyntaxException e) {
            report(source, e, line);
            return 0;
        }
        try {
            return chain.executeAll(source, (context, success, result) -> { });
        } catch (CommandSyntaxException e) {
            source.sendFailure(ComponentMessages.component(e.getRawMessage()));
        } catch (RuntimeException e) {
            String text = e.getMessage() == null ? e.getClass().getName() : e.getMessage();
            source.sendFailure(Component.translatable("command.failed")
                    .hoverEvent(HoverEvent.showText(Component.text(text))));
            logger.log(Level.SEVERE, "Command exception: /" + line, e);
            String[] words = line.split(" ", -1);
            Command command = map.getCommand(words[0]);
            if (command != null) {
                Faults.report(new ServerCommandException(e, command, sender,
                        Arrays.copyOfRange(words, 1, words.length)));
            }
        }
        return 0;
    }

    private static @Nullable CommandSyntaxException parseError(ParseResults<CommandSourceStack> parse) {
        if (!parse.getReader().canRead()) {
            return null;
        }
        if (parse.getExceptions().size() == 1) {
            return parse.getExceptions().values().iterator().next();
        }
        return parse.getContext().getRange().isEmpty()
                ? CommandSyntaxException.BUILT_IN_EXCEPTIONS.dispatcherUnknownCommand().createWithContext(parse.getReader())
                : CommandSyntaxException.BUILT_IN_EXCEPTIONS.dispatcherUnknownArgument().createWithContext(parse.getReader());
    }

    private static void report(SourceStack source, CommandSyntaxException e, String line) {
        Component message = ComponentMessages.component(e.getRawMessage());
        Component context = context(e, line);
        if (UnknownCommandEvent.getHandlerList().getRegisteredListeners().length == 0) {
            source.sendFailure(message);
            if (context != null) {
                source.sendFailure(context);
            }
            return;
        }
        Component usual = Component.text().color(NamedTextColor.RED).append(message).build();
        if (context != null) {
            usual = usual.append(Component.newline()).append(context);
        }
        Component shown = ServerHooks.unknownCommand(source, line, usual);
        if (shown != null) {
            source.sendFailure(shown);
        }
    }

    // The end of the input with a pointer to the error.
    private static @Nullable Component context(CommandSyntaxException e, String line) {
        String input = e.getInput();
        if (input == null || e.getCursor() < 0) {
            return null;
        }
        int cursor = Math.min(input.length(), e.getCursor());
        Component context = Component.empty().color(NamedTextColor.GRAY)
                .clickEvent(ClickEvent.suggestCommand("/" + line));
        if (cursor > 10) {
            context = context.append(Component.text("..."));
        }
        context = context.append(Component.text(input.substring(Math.max(0, cursor - 10), cursor)));
        if (cursor < input.length()) {
            context = context.append(Component.text(input.substring(cursor), NamedTextColor.RED, TextDecoration.UNDERLINED));
        }
        return context.append(Component.translatable("command.context.here", NamedTextColor.RED, TextDecoration.ITALIC));
    }

    /** Suggests for a command line. */
    public Suggestions suggest(CommandSender sender, String line) {
        return suggest(dispatcher, SourceStack.of(sender), line);
    }

    /** Suggests for a line of a dispatcher and gives up on slow plugins. */
    public static <S> Suggestions suggest(CommandDispatcher<S> dispatcher, S source, String line) {
        try {
            return dispatcher.getCompletionSuggestions(dispatcher.parse(line, source), line.length())
                    .get(2, TimeUnit.SECONDS);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        } catch (Exception e) {
            Logger.getLogger("Magnetite").log(Level.WARNING, "Suggestions failed for /" + line, e);
        }
        return new Suggestions(StringRange.at(line.length()), List.of());
    }

    /** Completes a command line. */
    public List<String> complete(CommandSender sender, String line) {
        return lastWords(line, suggest(sender, line));
    }

    /** Returns what suggestions make of the last word of a line. */
    public static List<String> lastWords(String line, Suggestions suggestions) {
        int word = line.lastIndexOf(' ') + 1;
        String head = line.substring(0, word);
        List<String> out = new ArrayList<>();
        for (Suggestion s : suggestions.getList()) {
            StringRange range = s.getRange();
            String applied = line.substring(0, Math.min(range.getStart(), line.length())) + s.getText();
            if (applied.startsWith(head)) {
                out.add(applied.substring(word));
            }
        }
        return out;
    }
}
