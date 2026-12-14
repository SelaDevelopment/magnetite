package dev.magnetite.bridge.plugin;

import dev.magnetite.bridge.net.PacketInterest;
import dev.magnetite.bridge.net.PlayerChannels;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassHierarchyResolver;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.CodeModel;
import java.lang.classfile.CodeTransform;
import java.lang.classfile.MethodModel;
import java.lang.classfile.Opcode;
import java.lang.classfile.constantpool.MemberRefEntry;
import java.lang.classfile.constantpool.MethodRefEntry;
import java.lang.classfile.constantpool.PoolEntry;
import java.lang.classfile.constantpool.Utf8Entry;
import java.lang.classfile.instruction.InvokeInstruction;
import java.lang.constant.ClassDesc;
import java.lang.constant.MethodTypeDesc;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/** Rewrites plugin bytecode for API types that became interfaces and item sounds that were keys. */
final class ApiRewriter {

    private static final String[] API_PREFIXES = {"org/bukkit/", "io/papermc/paper/", "com/destroystokyo/paper/"};

    // Sounds of item components were keys until 26.4.
    private static final String COMPONENTS = "io/papermc/paper/datacomponent/item/";
    private static final ClassDesc KEY = ClassDesc.of("net.kyori.adventure.key.Key");
    private static final ClassDesc SOUND = ClassDesc.of("org.bukkit.Sound");
    private static final ClassDesc OLD_SOUNDS = ClassDesc.of("dev.magnetite.bridge.plugin.OldSounds");

    private final ClassLoader api;
    private final Map<String, Boolean> interfaces = new ConcurrentHashMap<>();

    ApiRewriter(ClassLoader api) {
        this.api = api;
    }

    /** Rewrites one class of a plugin if it needs it. */
    byte[] rewrite(byte[] bytes, ClassLoader plugin) {
        // Stack maps need the supertypes of plugin classes, unknown ones count as plain objects.
        ClassFile files = ClassFile.of(ClassFile.ClassHierarchyResolverOption.of(ClassHierarchyResolver
                .ofResourceParsing(plugin).orElse(type -> ClassHierarchyResolver.ClassHierarchyInfo.ofInterface())));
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
            if (entry instanceof MemberRefEntry ref && (ref instanceof MethodRefEntry
                    && isApiInterface(ref.owner().asInternalName()) || isOldSound(ref))) {
                needed = true;
                break;
            }
        }
        if (!needed) {
            return bytes;
        }
        CodeTransform calls = (builder, element) -> {
            if (element instanceof InvokeInstruction call && isOldSound(call.method())) {
                translateSound(builder, call);
            } else if (element instanceof InvokeInstruction call && isOldClassCall(call)) {
                Opcode opcode = call.opcode() == Opcode.INVOKEVIRTUAL ? Opcode.INVOKEINTERFACE : call.opcode();
                builder.invoke(opcode, call.owner().asSymbol(), call.name().stringValue(), call.typeSymbol(), true);
            } else {
                builder.with(element);
            }
        };
        return files.transformClass(model, ClassTransform.transformingMethodBodies(this::hasOldCall, calls));
    }

    private boolean hasOldCall(MethodModel method) {
        return method.code().stream().flatMap(CodeModel::elementStream).anyMatch(element ->
                element instanceof InvokeInstruction call && (isOldSound(call.method()) || isOldClassCall(call)));
    }

    private boolean isOldClassCall(InvokeInstruction call) {
        return !call.isInterface() && isApiInterface(call.owner().asInternalName());
    }

    private static boolean isOldSound(MemberRefEntry ref) {
        return ref.owner().asInternalName().startsWith(COMPONENTS)
                && ref.name().stringValue().toLowerCase(Locale.ROOT).contains("sound")
                && ref.type().stringValue().contains(KEY.descriptorString());
    }

    // The key is the only argument or the result.
    private static void translateSound(CodeBuilder builder, InvokeInstruction call) {
        MethodTypeDesc old = call.typeSymbol();
        MethodTypeDesc now = old;
        if (old.parameterCount() == 1 && old.parameterType(0).equals(KEY)) {
            builder.invokestatic(OLD_SOUNDS, "sound", MethodTypeDesc.of(SOUND, KEY));
            now = now.changeParameterType(0, SOUND);
        }
        boolean gives = old.returnType().equals(KEY);
        if (gives) {
            now = now.changeReturnType(SOUND);
        }
        builder.invoke(call.opcode(), call.owner().asSymbol(), call.name().stringValue(), now, call.isInterface());
        if (gives) {
            builder.invokestatic(OLD_SOUNDS, "key", MethodTypeDesc.of(KEY, SOUND));
        }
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
