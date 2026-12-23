package dev.magnetite.bridge.plugin;

import java.lang.classfile.CodeBuilder;
import java.lang.classfile.Opcode;
import java.lang.classfile.TypeKind;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import org.jspecify.annotations.Nullable;

/** Translates the calls of plugin classes that pass numbered materials to the plugin API. */
final class NumberedCalls {

    /** A call of the plugin API. */
    record Target(Opcode opcode, String owner, String name, MethodTypeDesc type) {
    }

    private record Call(String name, String type) {
    }

    private record Helper(Class<?> receiver, MethodTypeDesc type) {
    }

    private static final String MATERIAL_DATA = "org/bukkit/material/";
    private static final String ITEM_STACK = "org/bukkit/inventory/ItemStack";
    private static final ClassDesc MATERIAL = ClassDesc.of("org.bukkit.Material");
    private static final ClassDesc CALLS = ClassDesc.of("dev.magnetite.bridge.plugin.OldCalls");
    private static final ClassDesc MATERIALS = ClassDesc.of("dev.magnetite.bridge.plugin.OldMaterials");
    private static final MethodTypeDesc CONVERT = MethodTypeDesc.of(MATERIAL, MATERIAL);
    private static final MethodTypeDesc OF_NUMBER = MethodTypeDesc.of(MATERIAL, ConstantDescs.CD_int);

    // These read the data value next to a numbered material or give one on purpose.
    private static final Set<String> KEPT = Set.of("setIngredient", "addIngredient", "removeIngredient", "setInput",
            "toLegacy", "fromLegacy", ConstantDescs.INIT_NAME);
    private static final String[] BLOCKS = {"org/bukkit/block/", "org/bukkit/event/block/", "org/bukkit/generator/",
        "org/bukkit/World", "org/bukkit/RegionAccessor", "org/bukkit/ChunkSnapshot", "org/bukkit/Bukkit",
        "org/bukkit/Server", "org/bukkit/entity/FallingBlock"};
    private static final Map<Call, List<Helper>> HELPERS = helpers();

    private final ClassLoader api;
    private final Map<String, Class<?>> types = new ConcurrentHashMap<>();

    NumberedCalls(ClassLoader api) {
        this.api = api;
    }

    // Every helper has the name of a call and takes its receiver first.
    private static Map<Call, List<Helper>> helpers() {
        Map<Call, List<Helper>> out = new HashMap<>();
        for (Method method : OldCalls.class.getDeclaredMethods()) {
            Class<?>[] takes = method.getParameterTypes();
            if (Modifier.isPublic(method.getModifiers())) {
                MethodTypeDesc type = MethodTypeDesc.of(describe(method.getReturnType()),
                        Arrays.stream(takes).map(NumberedCalls::describe).toList());
                out.computeIfAbsent(new Call(method.getName(), type.dropParameterTypes(0, 1).descriptorString()),
                        call -> new ArrayList<>()).add(new Helper(takes[0], type));
            }
        }
        return out;
    }

    private static ClassDesc describe(Class<?> type) {
        return type.describeConstable().orElseThrow();
    }

    private Class<?> type(String owner) {
        return types.computeIfAbsent(owner, name -> {
            try {
                return Class.forName(name.replace('/', '.'), false, api);
            } catch (ClassNotFoundException | LinkageError e) {
                return Void.class;
            }
        });
    }

    private @Nullable MethodTypeDesc helper(Target call) {
        if (call.opcode == Opcode.INVOKESTATIC || call.opcode == Opcode.INVOKESPECIAL) {
            return null;
        }
        for (Helper helper : HELPERS.getOrDefault(new Call(call.name, call.type.descriptorString()), List.of())) {
            if (helper.receiver.isAssignableFrom(type(call.owner))) {
                return helper.type;
            }
        }
        return null;
    }

    // A data value after the material belongs to it.
    private static boolean takesMaterial(MethodTypeDesc type, int place) {
        return type.parameterType(place).equals(MATERIAL)
                && (place + 1 == type.parameterCount() || !type.parameterType(place + 1).equals(ConstantDescs.CD_byte));
    }

    private static boolean converts(Target call, boolean old) {
        if (call.owner.startsWith(MATERIAL_DATA) || KEPT.contains(call.name) || !ApiRewriter.isApi(call.owner)) {
            return false;
        }
        for (int i = 0; i < call.type.parameterCount(); i++) {
            if (takesMaterial(call.type, i)) {
                return true;
            }
        }
        return old && call.type.returnType().equals(MATERIAL);
    }

    // Items and material data once took the number itself.
    private boolean takesNumber(Target call) {
        if (!call.name.equals(ConstantDescs.INIT_NAME) || call.type.parameterCount() == 0
                || !call.type.parameterType(0).equals(ConstantDescs.CD_int)
                || !call.owner.equals(ITEM_STACK) && !call.owner.startsWith(MATERIAL_DATA)) {
            return false;
        }
        List<List<ClassDesc>> made = Arrays.stream(type(call.owner).getDeclaredConstructors())
                .map(one -> Arrays.stream(one.getParameterTypes()).map(NumberedCalls::describe).toList()).toList();
        return !made.contains(call.type.parameterList())
                && made.contains(call.type.changeParameterType(0, MATERIAL).parameterList());
    }

    /** Tells whether a call names a material. */
    boolean applies(Target call, boolean old) {
        return old && (takesNumber(call) || helper(call) != null) || converts(call, old);
    }

    /** Returns the type of the method that takes over a call. */
    @Nullable MethodTypeDesc replacement(Target call, boolean old) {
        return old ? helper(call) : null;
    }

    /** Writes a call with its materials translated around the plain one. */
    void write(CodeBuilder code, Target call, boolean old, Runnable plain) {
        MethodTypeDesc type = call.type;
        MethodTypeDesc helper = replacement(call, old);
        if (helper != null) {
            code.invokestatic(CALLS, call.name, helper);
            return;
        }
        if (old && takesNumber(call)) {
            int[] kept = store(code, type, 0);
            code.invokestatic(MATERIALS, "ofNumber", OF_NUMBER);
            load(code, type, 1, kept, "");
            code.invokespecial(ClassDesc.ofInternalName(call.owner), call.name, type.changeParameterType(0, MATERIAL));
            return;
        }
        boolean block = Arrays.stream(BLOCKS).anyMatch(call.owner::startsWith);
        for (int i = 0; i < type.parameterCount(); i++) {
            if (takesMaterial(type, i)) {
                int[] kept = store(code, type, i);
                load(code, type, i, kept, block ? "block" : "item");
                break;
            }
        }
        plain.run();
        if (old && type.returnType().equals(MATERIAL)) {
            code.invokestatic(MATERIALS, block ? "oldBlock" : "oldItem", CONVERT);
        }
    }

    // Moves the arguments after a place from the stack to new variables.
    private static int[] store(CodeBuilder code, MethodTypeDesc type, int place) {
        int[] kept = new int[type.parameterCount()];
        Arrays.fill(kept, -1);
        for (int i = kept.length - 1; i > place; i--) {
            TypeKind kind = TypeKind.from(type.parameterType(i));
            kept[i] = code.allocateLocal(kind);
            code.storeLocal(kind, kept[i]);
        }
        return kept;
    }

    // The argument before the first moved one is still on the stack.
    private static void load(CodeBuilder code, MethodTypeDesc type, int from, int[] kept, String convert) {
        for (int i = from; i < kept.length; i++) {
            if (kept[i] >= 0) {
                code.loadLocal(TypeKind.from(type.parameterType(i)), kept[i]);
            }
            if (!convert.isEmpty() && takesMaterial(type, i)) {
                code.invokestatic(MATERIALS, convert, CONVERT);
            }
        }
    }
}
