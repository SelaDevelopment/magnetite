package dev.magnetite.bridge.command;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.mojang.brigadier.CommandDispatcher;
import com.mojang.brigadier.StringReader;
import com.mojang.brigadier.arguments.ArgumentType;
import com.mojang.brigadier.arguments.IntegerArgumentType;
import com.mojang.brigadier.arguments.LongArgumentType;
import com.mojang.brigadier.arguments.StringArgumentType;
import com.mojang.brigadier.tree.LiteralCommandNode;
import dev.magnetite.bridge.Wire;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import io.papermc.paper.command.brigadier.Commands;
import io.papermc.paper.command.brigadier.argument.ArgumentTypes;
import io.papermc.paper.command.brigadier.argument.SerializableArgumentMapper;
import java.lang.reflect.Array;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.Location;
import org.bukkit.command.CommandSender;
import org.junit.jupiter.api.Test;

/** Checks the client command tree encoding of plugin Brigadier nodes. */
class CommandTreeTest {

    /** One decoded node. */
    private record Node(int flags, List<Integer> children, int redirect, String name, String parser, byte[] props,
            String suggestions) {
    }

    private static List<Node> decode(byte[] bytes, List<Integer> roots) {
        Wire.Reader in = new Wire.Reader(bytes);
        int n = in.i32();
        List<Node> out = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            int flags = in.i32();
            int kids = in.i32();
            List<Integer> children = new ArrayList<>();
            for (int k = 0; k < kids; k++) {
                children.add(in.i32());
            }
            int redirect = (flags & 8) != 0 ? in.i32() : -2;
            String name = in.text();
            String parser = "";
            byte[] props = new byte[0];
            String suggestions = "";
            if ((flags & 3) == 2) {
                parser = in.text();
                props = in.bytes();
                if ((flags & 16) != 0) {
                    suggestions = in.text();
                }
            }
            out.add(new Node(flags, children, redirect, name, parser, props, suggestions));
        }
        int count = in.i32();
        for (int i = 0; i < count; i++) {
            roots.add(in.i32());
        }
        return out;
    }

    private static Node child(List<Node> nodes, Node parent, String name) {
        for (int c : parent.children()) {
            if (nodes.get(c).name().equals(name)) {
                return nodes.get(c);
            }
        }
        throw new AssertionError("no child " + name);
    }

    @Test
    void argumentsKeepTheirParsersAndRedirectsPointAtTheirTarget() {
        CommandDispatcher<CommandSourceStack> dispatcher = new CommandDispatcher<>();
        LiteralCommandNode<CommandSourceStack> demo = dispatcher.register(Commands.literal("demo")
                .then(Commands.argument("n", IntegerArgumentType.integer(1, 10)).executes(c -> 1))
                .then(Commands.literal("say")
                        .then(Commands.argument("text", Arguments.as("minecraft:message",
                                StringArgumentType.greedyString())).executes(c -> 1)))
                .then(Commands.literal("word")
                        .then(Commands.argument("w", StringArgumentType.word())
                                .suggests((c, b) -> b.buildFuture()).executes(c -> 1)))
                .then(Commands.literal("hidden").requires(s -> false).executes(c -> 1)));
        dispatcher.register(Commands.literal("d").redirect(demo));
        dispatcher.register(Commands.literal("loop").redirect(dispatcher.getRoot()));

        List<Integer> roots = new ArrayList<>();
        List<Node> nodes = decode(CommandTree.encode(dispatcher.getRoot(), List.of("demo", "d", "loop", "none"),
                null), roots);
        assertEquals(3, roots.size());
        Node top = nodes.get(roots.get(0));
        assertEquals("demo", top.name());
        assertEquals(1, top.flags() & 3);

        Node n = child(nodes, top, "n");
        assertEquals("minecraft:integer", n.parser());
        assertArrayEquals(new byte[] {3, 0, 0, 0, 1, 0, 0, 0, 10}, n.props());
        assertTrue((n.flags() & 4) != 0, "executable");

        Node text = child(nodes, child(nodes, top, "say"), "text");
        assertEquals("minecraft:message", text.parser());
        assertEquals(0, text.props().length);
        assertEquals(0, text.flags() & 16, "the client completes vanilla parsers itself");

        Node w = child(nodes, child(nodes, top, "word"), "w");
        assertEquals("minecraft:word", w.parser());
        assertEquals(0, w.props().length);
        assertEquals(CommandTree.ASK_SERVER, w.suggestions());

        // With no source every node goes out.
        Node hidden = child(nodes, top, "hidden");
        assertTrue((hidden.flags() & 32) != 0, "restricted");
        assertEquals(0, n.flags() & 32);

        Node alias = nodes.get(roots.get(1));
        assertEquals(roots.get(0), alias.redirect());
        Node loop = nodes.get(roots.get(2));
        assertEquals(-1, loop.redirect(), "a redirect to the root points at the whole tree");
    }

    @Test
    void sourcesOnlySeeNodesTheyMayUse() {
        CommandDispatcher<CommandSourceStack> dispatcher = new CommandDispatcher<>();
        dispatcher.register(Commands.literal("open").then(Commands.literal("secret").requires(s -> false)
                .executes(c -> 1)).executes(c -> 1));
        dispatcher.register(Commands.literal("closed").requires(s -> false).executes(c -> 1));
        CommandSourceStack source = SourceStack.at(sender(), new Location(null, 0, 0, 0), null);
        List<Integer> roots = new ArrayList<>();
        List<Node> nodes = decode(CommandTree.encode(dispatcher.getRoot(), List.of("open", "closed"), source), roots);
        assertEquals(1, roots.size());
        Node open = nodes.get(roots.get(0));
        assertEquals("open", open.name());
        assertTrue(open.children().isEmpty(), "secret is filtered");
        assertFalse(nodes.stream().anyMatch(x -> x.name().equals("closed")));
    }

    @Test
    void unknownTypesFallBackToStringsTheServerCompletes() {
        CommandTree.Parser leaf = CommandTree.parser(new ArgumentType<Object>() {
            @Override
            public Object parse(StringReader reader) {
                return reader.readUnquotedString();
            }
        }, false);
        assertEquals("minecraft:greedy_string", leaf.name());
        assertEquals(0, leaf.properties().length);
        assertTrue(leaf.askServer());
        assertArrayEquals(new byte[] {(byte) 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5},
                CommandTree.parser(LongArgumentType.longArg(0, 5), false)
                        .properties());
    }

    // A sender with a name and nothing else.
    private static CommandSender sender() {
        return (CommandSender) Proxy.newProxyInstance(
                CommandTreeTest.class.getClassLoader(), new Class<?>[] {CommandSender.class},
                (proxy, method, args) -> {
                    Class<?> r = method.getReturnType();
                    if (method.getName().equals("getName")) {
                        return "tester";
                    }
                    if (!r.isPrimitive() || r == void.class) {
                        return null;
                    }
                    return Array.get(Array.newInstance(r, 1), 0);
                });
    }

    @Test
    void pluginsLearnWhichArgumentTypesClientsKnow() {
        assertTrue(SerializableArgumentMapper.canMapToSerializable(IntegerArgumentType.integer()));
        assertTrue(SerializableArgumentMapper.canMapToSerializable(ArgumentTypes.player()));
        ArgumentType<String> own = reader -> reader.readString();
        assertFalse(SerializableArgumentMapper.canMapToSerializable(own));
        assertThrows(IllegalArgumentException.class, () -> SerializableArgumentMapper.serializableOrThrow(own));
    }
}
