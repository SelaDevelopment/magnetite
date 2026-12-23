// Magnetite class under the Paper name plugins look up. Not Paper code.
package io.papermc.paper.command.brigadier.argument;

import com.mojang.brigadier.arguments.ArgumentType;
import com.mojang.brigadier.arguments.BoolArgumentType;
import com.mojang.brigadier.arguments.DoubleArgumentType;
import com.mojang.brigadier.arguments.FloatArgumentType;
import com.mojang.brigadier.arguments.IntegerArgumentType;
import com.mojang.brigadier.arguments.LongArgumentType;
import com.mojang.brigadier.arguments.StringArgumentType;
import com.mojang.brigadier.tree.ArgumentCommandNode;
import dev.magnetite.bridge.command.Arguments;

/** Tells plugins which argument types clients know. The command tree writes these types as they are. */
public final class SerializableArgumentMapper {

    private SerializableArgumentMapper() {
    }

    /** Tells whether clients know a type. */
    public static boolean canMapToSerializable(ArgumentType<?> type) {
        return switch (type) {
            case BoolArgumentType b -> true;
            case DoubleArgumentType d -> true;
            case FloatArgumentType f -> true;
            case IntegerArgumentType i -> true;
            case LongArgumentType l -> true;
            case StringArgumentType s -> true;
            default -> type instanceof Arguments.Native<?>;
        };
    }

    /** Returns a type clients know. Throws for the types of plugins. */
    public static <T> ArgumentType<T> serializableOrThrow(ArgumentType<T> type) {
        if (!canMapToSerializable(type)) {
            throw new IllegalArgumentException("Clients do not know the argument type " + type.getClass().getName());
        }
        return type;
    }

    /** Returns a node with a type clients know. Throws for the types of plugins. */
    public static <S, T> ArgumentCommandNode<S, T> serializableOrThrow(ArgumentCommandNode<S, T> node) {
        serializableOrThrow(node.getType());
        return node;
    }
}
