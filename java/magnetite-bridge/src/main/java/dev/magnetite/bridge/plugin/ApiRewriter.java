package dev.magnetite.bridge.plugin;

import dev.magnetite.bridge.net.PacketInterest;
import dev.magnetite.bridge.net.PlayerChannels;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeTransform;
import java.lang.classfile.Opcode;
import java.lang.classfile.constantpool.MethodRefEntry;
import java.lang.classfile.constantpool.PoolEntry;
import java.lang.classfile.constantpool.Utf8Entry;
import java.lang.classfile.instruction.InvokeInstruction;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/** Rewrites plugin bytecode for API types that became interfaces, such as Biome and Sound. */
final class ApiRewriter {

    private static final String[] API_PREFIXES = {"org/bukkit/", "io/papermc/paper/", "com/destroystokyo/paper/"};

    private final ClassLoader api;
    private final Map<String, Boolean> interfaces = new ConcurrentHashMap<>();

    ApiRewriter(ClassLoader api) {
        this.api = api;
    }

    /** Rewrites one class if it needs it. */
    byte[] rewrite(byte[] bytes) {
        ClassFile files = ClassFile.of();
        ClassModel model;
        try {
            model = files.parse(bytes);
        } catch (IllegalArgumentException e) {
            return bytes;
        }
        // With Minecraft classes, hooked connections decode the packets plugin classes name.
        if (PlayerChannels.layer() != null) {
            for (PoolEntry entry : model.constantPool()) {
                if (entry instanceof Utf8Entry text && text.length() > 20) {
                    String s = text.stringValue();
                    if (s.contains("net/minecraft/network") || s.contains("net.minecraft.network")) {
                        PacketInterest.note(s);
                    }
                }
            }
        }
        boolean needed = false;
        for (PoolEntry entry : model.constantPool()) {
            if (entry instanceof MethodRefEntry ref && isApiInterface(ref.owner().asInternalName())) {
                needed = true;
                break;
            }
        }
        if (!needed) {
            return bytes;
        }
        CodeTransform calls = (builder, element) -> {
            if (element instanceof InvokeInstruction call && !call.isInterface()
                    && isApiInterface(call.owner().asInternalName())) {
                Opcode opcode = call.opcode() == Opcode.INVOKEVIRTUAL ? Opcode.INVOKEINTERFACE : call.opcode();
                builder.invoke(opcode, call.owner().asSymbol(), call.name().stringValue(), call.typeSymbol(), true);
            } else {
                builder.with(element);
            }
        };
        return files.transformClass(model, ClassTransform.transformingMethodBodies(calls));
    }

    private boolean isApiInterface(String internalName) {
        boolean api = false;
        for (String prefix : API_PREFIXES) {
            if (internalName.startsWith(prefix)) {
                api = true;
                break;
            }
        }
        if (!api) {
            return false;
        }
        return interfaces.computeIfAbsent(internalName, name -> {
            try {
                return Class.forName(name.replace('/', '.'), false, this.api).isInterface();
            } catch (ClassNotFoundException | LinkageError e) {
                return false;
            }
        });
    }
}
