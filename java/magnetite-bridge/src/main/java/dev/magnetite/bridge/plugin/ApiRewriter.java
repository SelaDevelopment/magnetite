package dev.magnetite.bridge.plugin;

import dev.magnetite.bridge.map.MagnetiteMapView;
import dev.magnetite.bridge.net.PacketInterest;
import dev.magnetite.bridge.net.PlayerChannels;
import java.lang.classfile.Attributes;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.CodeModel;
import java.lang.classfile.CodeTransform;
import java.lang.classfile.MethodModel;
import java.lang.classfile.Opcode;
import java.lang.classfile.constantpool.ClassEntry;
import java.lang.classfile.constantpool.FieldRefEntry;
import java.lang.classfile.constantpool.MemberRefEntry;
import java.lang.classfile.constantpool.MethodRefEntry;
import java.lang.classfile.constantpool.PoolEntry;
import java.lang.classfile.constantpool.Utf8Entry;
import java.lang.classfile.instruction.InvokeDynamicInstruction;
import java.lang.classfile.instruction.InvokeInstruction;
import java.lang.constant.ClassDesc;
import java.lang.constant.MethodTypeDesc;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.jspecify.annotations.Nullable;

/** Rewrites plugin bytecode for changed API types, numbered materials, item sounds that were keys and slow map calls. */
final class ApiRewriter {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static final String[] API_PREFIXES = {"org/bukkit/", "io/papermc/paper/", "com/destroystokyo/paper/"};

    // Sounds of item components were keys until 26.4.
    private static final String COMPONENTS = "io/papermc/paper/datacomponent/item/";
    private static final ClassDesc KEY = ClassDesc.of("net.kyori.adventure.key.Key");
    private static final ClassDesc SOUND = ClassDesc.of("org.bukkit.Sound");
    private static final ClassDesc OLD_SOUNDS = ClassDesc.of("dev.magnetite.bridge.plugin.OldSounds");

    private static final String MAP_VIEW = "org/bukkit/craftbukkit/map/CraftMapView";

    // Looking up a value that is there locks part of the map.
    private static final Set<String> MAPS = Set.of("java/util/Map", "java/util/concurrent/ConcurrentMap",
            "java/util/concurrent/ConcurrentHashMap");
    private static final String COMPUTE = "(Ljava/lang/Object;Ljava/util/function/Function;)Ljava/lang/Object;";
    private static final ClassDesc PLUGIN_MAPS = ClassDesc.of("dev.magnetite.bridge.plugin.PluginMaps");
    private static final MethodTypeDesc PLUGIN_COMPUTE = MethodTypeDesc.ofDescriptor(
            "(Ljava/util/Map;Ljava/lang/Object;Ljava/util/function/Function;)Ljava/lang/Object;");

    private final ClassLoader api;
    private final PluginAge age;
    private final NumberedCalls numbered;
    private final Map<String, Boolean> interfaces = new ConcurrentHashMap<>();

    ApiRewriter(ClassLoader api) {
        this(api, PluginAge.CURRENT);
    }

    /** Creates the rewriter of a plugin that may be older than the plugin API. */
    ApiRewriter(ClassLoader api, PluginAge age) {
        this.api = api;
        this.age = age;
        this.numbered = new NumberedCalls(api);
    }

    /** Rewrites one class of a plugin if it needs it. */
    byte[] rewrite(byte[] original, ClassLoader plugin) {
        byte[] bytes;
        OldApi.Numbers numbers;
        try {
            ClassNames names = new ClassNames(original);
            numbers = OldApi.numbers(names, age);
            bytes = OldApi.update(names, this::isApiInterface, numbers, age);
        } catch (IllegalArgumentException | IndexOutOfBoundsException e) {
            return original;
        }
        // The calls keep their stack so the stack maps of the class stay right.
        ClassFile files = ClassFile.of(ClassFile.StackMapsOption.DROP_STACK_MAPS);
        ClassModel model;
        try {
            model = files.parse(bytes);
        } catch (IllegalArgumentException e) {
            return bytes;
        }
        // Hooked connections decode the packets plugin classes name with Minecraft classes.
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
            if (entry instanceof ClassEntry named && named.asInternalName().equals(MAP_VIEW)) {
                MagnetiteMapView.shareAll();
            }
            if (entry instanceof MemberRefEntry ref && (ref instanceof MethodRefEntry
                    && isApiInterface(ref.owner().asInternalName()) || isOldSound(ref) || isMapCall(ref)
                    || isNumbered(ref, numbers))) {
                needed = true;
                break;
            }
        }
        if (!needed) {
            return bytes;
        }
        NumberedHandles handles = numbers == OldApi.Numbers.NONE ? null
                : new NumberedHandles(numbered, model, numbers == OldApi.Numbers.ALL);
        CodeTransform calls = (builder, element) -> {
            if (element instanceof InvokeInstruction call && isOldSound(call.method())) {
                translateSound(builder, call);
            } else if (element instanceof InvokeInstruction call && isMapCall(call)) {
                builder.invokestatic(PLUGIN_MAPS, "computeIfAbsent", PLUGIN_COMPUTE);
            } else if (handles != null && element instanceof InvokeInstruction call && handles.applies(call)) {
                handles.write(builder, call, () -> plain(builder, call));
            } else if (handles != null && element instanceof InvokeDynamicInstruction call) {
                handles.write(builder, call);
            } else if (element instanceof InvokeInstruction call) {
                plain(builder, call);
            } else {
                builder.with(element);
            }
        };
        try {
            return translate(files, model, calls, handles);
        } catch (RuntimeException e) {
            // Odd class files stay as they are.
            LOGGER.log(Level.FINE, "Could not translate the class " + model.thisClass().asInternalName(), e);
            return bytes;
        }
    }

    // Types that became interfaces need the other kind of call.
    private void plain(CodeBuilder builder, InvokeInstruction call) {
        if (isOldClassCall(call)) {
            Opcode opcode = call.opcode() == Opcode.INVOKEVIRTUAL ? Opcode.INVOKEINTERFACE : call.opcode();
            builder.invoke(opcode, call.owner().asSymbol(), call.name().stringValue(), call.typeSymbol(), true);
        } else {
            builder.with(call);
        }
    }

    private boolean isNumbered(MemberRefEntry ref, OldApi.Numbers numbers) {
        return numbers != OldApi.Numbers.NONE && !(ref instanceof FieldRefEntry)
                && numbered.applies(NumberedHandles.target(Opcode.INVOKEVIRTUAL, ref), numbers == OldApi.Numbers.ALL);
    }

    private byte[] translate(ClassFile files, ClassModel model, CodeTransform calls,
            @Nullable NumberedHandles handles) {
        ClassTransform methods = (type, part) -> {
            if (part instanceof MethodModel method && hasOldCall(method, handles)) {
                type.transformMethod(method, (body, element) -> {
                    if (element instanceof CodeModel code) {
                        body.transformCode(code, calls.andThen(CodeTransform.endHandler(end ->
                                code.findAttribute(Attributes.stackMapTable()).ifPresent(end::with))));
                    } else {
                        body.with(element);
                    }
                });
            } else {
                type.with(part);
            }
        };
        return files.transformClass(model, handles == null ? methods
                : methods.andThen(ClassTransform.endHandler(handles::finish)));
    }

    private boolean hasOldCall(MethodModel method, @Nullable NumberedHandles handles) {
        return method.code().stream().flatMap(CodeModel::elementStream).anyMatch(element ->
                element instanceof InvokeInstruction call
                        && (isOldSound(call.method()) || isMapCall(call) || isOldClassCall(call)
                                || handles != null && handles.applies(call))
                        || handles != null && element instanceof InvokeDynamicInstruction);
    }

    private static boolean isMapCall(InvokeInstruction call) {
        return call.opcode() != Opcode.INVOKESPECIAL && isMapCall(call.method());
    }

    private static boolean isMapCall(MemberRefEntry ref) {
        return ref.name().equalsString("computeIfAbsent") && ref.type().equalsString(COMPUTE)
                && MAPS.contains(ref.owner().asInternalName());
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

    /** Tells whether a class belongs to the plugin API. */
    static boolean isApi(String internalName) {
        for (String prefix : API_PREFIXES) {
            if (internalName.startsWith(prefix)) {
                return true;
            }
        }
        return false;
    }

    private boolean isApiInterface(String internalName) {
        if (!isApi(internalName)) {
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
