package dev.magnetite.bridge.command;

import com.mojang.brigadier.arguments.ArgumentType;
import com.mojang.brigadier.arguments.BoolArgumentType;
import com.mojang.brigadier.arguments.DoubleArgumentType;
import com.mojang.brigadier.arguments.FloatArgumentType;
import com.mojang.brigadier.arguments.IntegerArgumentType;
import com.mojang.brigadier.arguments.LongArgumentType;
import com.mojang.brigadier.arguments.StringArgumentType;
import com.mojang.brigadier.context.CommandContext;
import com.mojang.brigadier.suggestion.SuggestionsBuilder;
import com.mojang.brigadier.tree.ArgumentCommandNode;
import com.mojang.brigadier.tree.CommandNode;
import com.mojang.brigadier.tree.LiteralCommandNode;
import dev.magnetite.bridge.Wire;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import io.papermc.paper.command.brigadier.argument.CustomArgumentType;
import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.lang.reflect.Array;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.Collection;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Predicate;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.command.CommandSender;
import org.jspecify.annotations.Nullable;

/** Writes Brigadier nodes the way the client command tree needs them, like vanilla sendCommands. */
final class CommandTree {

    static final String ASK_SERVER = "minecraft:ask_server";

    private static final int LITERAL = 1;
    private static final int ARGUMENT = 2;
    private static final int EXECUTABLE = 4;
    private static final int REDIRECT = 8;
    private static final int SUGGESTIONS = 16;
    private static final int RESTRICTED = 32;

    private final CommandNode<CommandSourceStack> root;
    private final @Nullable CommandSourceStack source;
    private final CommandSourceStack nobody;
    private final List<CommandNode<CommandSourceStack>> nodes = new ArrayList<>();
    private final Map<CommandNode<CommandSourceStack>, Integer> index = new IdentityHashMap<>();

    private CommandTree(CommandNode<CommandSourceStack> root, @Nullable CommandSourceStack source) {
        this.root = root;
        this.source = source;
        this.nobody = new SourceStack(noPermissions(), new Location(null, 0, 0, 0), null);
    }

    /** A vanilla parser name with its network properties. */
    record Parser(String name, byte[] properties, boolean askServer) {
    }

    /** Encodes the root commands with these labels. */
    static byte[] encode(CommandNode<CommandSourceStack> root, Collection<String> labels,
            @Nullable CommandSourceStack source) {
        CommandTree t = new CommandTree(root, source);
        List<Integer> roots = new ArrayList<>();
        for (String label : labels) {
            CommandNode<CommandSourceStack> node = root.getChild(label);
            if (node instanceof LiteralCommandNode<CommandSourceStack> && t.usable(node)) {
                roots.add(t.add(node));
            }
        }
        return t.write(roots);
    }

    private boolean usable(CommandNode<CommandSourceStack> node) {
        if (source == null) {
            return true;
        }
        try {
            return node.canUse(source);
        } catch (RuntimeException e) {
            return false;
        }
    }

    private int add(CommandNode<CommandSourceStack> node) {
        Integer known = index.get(node);
        if (known != null) {
            return known;
        }
        int at = nodes.size();
        nodes.add(node);
        index.put(node, at);
        for (CommandNode<CommandSourceStack> child : node.getChildren()) {
            if (usable(child)) {
                add(child);
            }
        }
        CommandNode<CommandSourceStack> target = node.getRedirect();
        if (target != null && target != root && usable(target)) {
            add(target);
        }
        return at;
    }

    // Vanilla marks a node restricted when a source without permissions cannot use it.
    private boolean restricted(CommandNode<CommandSourceStack> node) {
        Predicate<CommandSourceStack> requirement = node.getRequirement();
        try {
            return requirement != null && !requirement.test(nobody);
        } catch (RuntimeException e) {
            return true;
        }
    }

    private byte[] write(List<Integer> roots) {
        Wire.Writer w = new Wire.Writer().i32(nodes.size());
        for (CommandNode<CommandSourceStack> node : nodes) {
            List<Integer> children = new ArrayList<>();
            for (CommandNode<CommandSourceStack> child : node.getChildren()) {
                Integer c = index.get(child);
                if (c != null) {
                    children.add(c);
                }
            }
            CommandNode<CommandSourceStack> target = node.getRedirect();
            int redirect = target == null ? -2 : target == root ? -1 : index.getOrDefault(target, -2);
            Parser parser = null;
            int flags = node instanceof ArgumentCommandNode<?, ?> ? ARGUMENT : LITERAL;
            if (node instanceof ArgumentCommandNode<CommandSourceStack, ?> arg) {
                parser = parser(arg.getType(), !node.getChildren().isEmpty());
                if (arg.getCustomSuggestions() != null || parser.askServer()) {
                    flags |= SUGGESTIONS;
                }
            }
            if (node.getCommand() != null) {
                flags |= EXECUTABLE;
            }
            if (redirect != -2) {
                flags |= REDIRECT;
            }
            if (restricted(node)) {
                flags |= RESTRICTED;
            }
            w.i32(flags).i32(children.size());
            for (int c : children) {
                w.i32(c);
            }
            if (redirect != -2) {
                w.i32(redirect);
            }
            w.text(node.getName());
            if (parser != null) {
                w.text(parser.name()).bytes(parser.properties());
                if ((flags & SUGGESTIONS) != 0) {
                    w.text(ASK_SERVER);
                }
            }
        }
        w.i32(roots.size());
        for (int r : roots) {
            w.i32(r);
        }
        return w.toBytes();
    }

    /** Finds the vanilla parser of an argument type, sending Paper types as their native type. */
    static Parser parser(ArgumentType<?> type, boolean hasChildren) {
        try {
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            DataOutputStream out = new DataOutputStream(bytes);
            String name;
            boolean ask = false;
            switch (type) {
                case Arguments.Native<?> n -> {
                    return new Parser(n.parser(), n.properties(), false);
                }
                case CustomArgumentType<?, ?> custom -> {
                    Parser inner = parser(custom.getNativeType(), hasChildren);
                    return new Parser(inner.name(), inner.properties(), inner.askServer() || suggestsItself(custom));
                }
                case BoolArgumentType b -> name = "minecraft:bool";
                case FloatArgumentType f -> {
                    name = "minecraft:float";
                    boolean min = f.getMinimum() != -Float.MAX_VALUE;
                    boolean max = f.getMaximum() != Float.MAX_VALUE;
                    out.writeByte((min ? 1 : 0) | (max ? 2 : 0));
                    if (min) {
                        out.writeFloat(f.getMinimum());
                    }
                    if (max) {
                        out.writeFloat(f.getMaximum());
                    }
                }
                case DoubleArgumentType d -> {
                    name = "minecraft:double";
                    boolean min = d.getMinimum() != -Double.MAX_VALUE;
                    boolean max = d.getMaximum() != Double.MAX_VALUE;
                    out.writeByte((min ? 1 : 0) | (max ? 2 : 0));
                    if (min) {
                        out.writeDouble(d.getMinimum());
                    }
                    if (max) {
                        out.writeDouble(d.getMaximum());
                    }
                }
                case IntegerArgumentType i -> {
                    name = "minecraft:integer";
                    boolean min = i.getMinimum() != Integer.MIN_VALUE;
                    boolean max = i.getMaximum() != Integer.MAX_VALUE;
                    out.writeByte((min ? 1 : 0) | (max ? 2 : 0));
                    if (min) {
                        out.writeInt(i.getMinimum());
                    }
                    if (max) {
                        out.writeInt(i.getMaximum());
                    }
                }
                case LongArgumentType l -> {
                    name = "minecraft:long";
                    boolean min = l.getMinimum() != Long.MIN_VALUE;
                    boolean max = l.getMaximum() != Long.MAX_VALUE;
                    out.writeByte((min ? 1 : 0) | (max ? 2 : 0));
                    if (min) {
                        out.writeLong(l.getMinimum());
                    }
                    if (max) {
                        out.writeLong(l.getMaximum());
                    }
                }
                case StringArgumentType s -> name = switch (s.getType()) {
                    case SINGLE_WORD -> "minecraft:word";
                    case QUOTABLE_PHRASE -> "minecraft:quoted_string";
                    case GREEDY_PHRASE -> "minecraft:greedy_string";
                };
                default -> {
                    // A type only the server knows, the client asks the server to complete it.
                    name = hasChildren ? "minecraft:word" : "minecraft:greedy_string";
                    ask = true;
                }
            }
            return new Parser(name, bytes.toByteArray(), ask);
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
    }

    // Paper asks the server only when a custom type completes on its own.
    private static boolean suggestsItself(CustomArgumentType<?, ?> custom) {
        try {
            return custom.getClass().getMethod("listSuggestions", CommandContext.class, SuggestionsBuilder.class)
                    .getDeclaringClass() != CustomArgumentType.class;
        } catch (NoSuchMethodException e) {
            return false;
        }
    }

    // A sender with no permissions, like the vanilla source the restricted flag is tested with.
    private static CommandSender noPermissions() {
        InvocationHandler h = (proxy, method, args) -> {
            switch (method.getName()) {
                case "getName" -> {
                    return "";
                }
                case "name", "displayName" -> {
                    return Component.empty();
                }
                case "getServer" -> {
                    return Bukkit.getServer();
                }
                case "hashCode" -> {
                    return System.identityHashCode(proxy);
                }
                case "equals" -> {
                    return proxy == args[0];
                }
                case "toString" -> {
                    return "NoPermissions";
                }
                default -> {
                    if (method.isDefault()) {
                        return InvocationHandler.invokeDefault(proxy, method, args);
                    }
                    Class<?> r = method.getReturnType();
                    if (!r.isPrimitive() || r == void.class) {
                        return null;
                    }
                    return Array.get(Array.newInstance(r, 1), 0);
                }
            }
        };
        return (CommandSender) Proxy.newProxyInstance(CommandSender.class.getClassLoader(),
                new Class<?>[] {CommandSender.class}, h);
    }
}
