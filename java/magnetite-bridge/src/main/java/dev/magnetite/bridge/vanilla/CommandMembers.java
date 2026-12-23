package dev.magnetite.bridge.vanilla;

import com.mojang.brigadier.CommandDispatcher;
import java.lang.classfile.ClassFile;
import java.lang.constant.ClassDesc;
import java.lang.constant.MethodTypeDesc;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import net.minecraft.commands.CommandSource;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;

/** Adds what leads from Minecraft commands to Bukkit. */
final class CommandMembers {

    private static final String UPSTREAM = "upstreamDispatcher";

    private static final ClassDesc DISPATCHER = ClassDesc.of("com.mojang.brigadier.CommandDispatcher");
    private static final ClassDesc SENDER = ClassDesc.of("org.bukkit.command.CommandSender");
    private static final ClassDesc STACK = ClassDesc.of("net.minecraft.commands.CommandSourceStack");
    private static final ClassDesc LIVE = ClassDesc.of("dev.magnetite.bridge.vanilla.LiveCommands");

    private CommandMembers() {
    }

    /** The fields. */
    private static final class Fields {

        static final VarHandle DISPATCHER_FIELD;
        static final VarHandle SOURCE;

        static {
            try {
                DISPATCHER_FIELD = MethodHandles.publicLookup()
                        .findVarHandle(Commands.class, UPSTREAM, CommandDispatcher.class);
                SOURCE = MethodHandles.privateLookupIn(CommandSourceStack.class, MethodHandles.lookup())
                        .findVarHandle(CommandSourceStack.class, "source", CommandSource.class);
            } catch (ReflectiveOperationException e) {
                throw new ExceptionInInitializerError(e);
            }
        }
    }

    /** Adds the members to the classes before they load. */
    static void add(ClassPatch patch) {
        patch.add("net/minecraft/commands/Commands", original -> ClassPatch.append(original,
                type -> type.withField(UPSTREAM, DISPATCHER, ClassFile.ACC_PUBLIC)));
        patch.add("net/minecraft/commands/CommandSourceStack", original -> ClassPatch.append(original,
                type -> type.withMethodBody("getBukkitSender", MethodTypeDesc.of(SENDER), ClassFile.ACC_PUBLIC,
                        code -> code.aload(0).invokestatic(LIVE, "sender", MethodTypeDesc.of(SENDER, STACK))
                                .areturn())));
    }

    /** Sets the dispatcher plugins add to. */
    static void upstream(Commands commands, CommandDispatcher<CommandSourceStack> dispatcher) {
        Fields.DISPATCHER_FIELD.set(commands, dispatcher);
    }

    /** Returns the dispatcher plugins add to. */
    @SuppressWarnings("unchecked")
    static CommandDispatcher<CommandSourceStack> upstream(Commands commands) {
        return (CommandDispatcher<CommandSourceStack>) Fields.DISPATCHER_FIELD.get(commands);
    }

    /** Returns what gets the messages of a command. */
    static CommandSource source(CommandSourceStack stack) {
        return (CommandSource) Fields.SOURCE.get(stack);
    }
}
