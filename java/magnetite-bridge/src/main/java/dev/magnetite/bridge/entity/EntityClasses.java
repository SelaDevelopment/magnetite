package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.ShapeClass;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.UncheckedIOException;
import java.lang.classfile.ClassBuilder;
import java.lang.classfile.ClassFile;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.lang.invoke.MethodHandles;
import java.lang.reflect.InvocationHandler;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.Keyed;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.craftbukkit.entity.CraftLivingEntity;
import org.bukkit.entity.Entity;
import org.bukkit.entity.HumanEntity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** Makes one CraftEntity class per entity interface. */
public final class EntityClasses {

    /** The package of the classes. */
    public static final String PACKAGE = CraftEntity.class.getPackageName() + ".";

    private static final String BUKKIT = Entity.class.getPackageName() + ".";
    private static final String MINECRAFT = "net.minecraft.world.entity.";
    private static final String NONE = "-";
    private static final ClassDesc CRAFT_ENTITY = ClassDesc.of(PACKAGE + "CraftEntity");
    private static final ClassDesc HOLDER = ClassDesc.of("net.minecraft.core.Holder");
    private static final ClassDesc HOLDERS = ClassDesc.of("dev.magnetite.bridge.vanilla.Holders");
    // Interfaces whose class name is taken.
    private static final Set<Class<?>> TAKEN = Set.of(Entity.class, LivingEntity.class, HumanEntity.class,
            Player.class);

    /** A class with its parent and its Bukkit interface and its Minecraft class. */
    private record Row(String name, String parent, Class<?> shape, String handle) {
    }

    private static final Map<String, Row> ROWS = rows();
    private static final Map<String, String[]> VARIANTS = variants();
    private static final Map<String, ShapeClass<? extends CraftEntity>> NAMED = new HashMap<>(Map.of(
            "CraftEntity", ShapeClass.root(CraftEntity.class),
            "CraftLivingEntity", ShapeClass.root(CraftLivingEntity.class)));
    private static final Map<String, Class<?>> NESTED = new HashMap<>();
    private static final Map<Class<?>, ShapeClass<? extends CraftEntity>> MADE = new ConcurrentHashMap<>();

    private EntityClasses() {
    }

    private static List<String[]> read(String file) {
        InputStream in = Objects.requireNonNull(EntityClasses.class.getResourceAsStream(file), file);
        try (BufferedReader lines = new BufferedReader(new InputStreamReader(in, StandardCharsets.UTF_8))) {
            return lines.lines().map(line -> line.split(" ")).toList();
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    private static Map<String, Row> rows() {
        Map<String, Row> out = new HashMap<>();
        for (String[] row : read("craft-entities.txt")) {
            try {
                out.put(row[0], new Row(row[0], row[1], Class.forName(BUKKIT + row[2]), row[3]));
            } catch (ClassNotFoundException e) {
                throw new IllegalStateException("The API has no " + row[2], e);
            }
        }
        return out;
    }

    private static Map<String, String[]> variants() {
        Map<String, String[]> out = new HashMap<>();
        for (String[] row : read("craft-variants.txt")) {
            out.put(row[0], row);
        }
        return out;
    }

    /** Makes an entity of an interface that answers through a handler. */
    public static Entity make(Class<? extends Entity> shape, InvocationHandler handler) {
        return MADE.computeIfAbsent(shape, EntityClasses::shaped).make(handler);
    }

    /** Returns the class of a name plugins look up. */
    public static @Nullable Class<?> find(String name) {
        String simple = name.startsWith(PACKAGE) ? name.substring(PACKAGE.length()) : "";
        if (ROWS.containsKey(simple)) {
            return named(simple).type();
        }
        return VARIANTS.containsKey(simple) && minecraft() ? nested(simple) : null;
    }

    private static boolean minecraft() {
        return Boolean.getBoolean("magnetite.vanilla");
    }

    // The parents come first.
    private static synchronized ShapeClass<? extends CraftEntity> named(String name) {
        ShapeClass<? extends CraftEntity> known = NAMED.get(name);
        if (known == null) {
            Row row = ROWS.get(name);
            known = named(row.parent).child(PACKAGE + name, row.shape, type -> handle(type, row));
            NAMED.put(name, known);
        }
        return known;
    }

    private static ShapeClass<? extends CraftEntity> shaped(Class<?> shape) {
        Row best = null;
        for (Row row : ROWS.values()) {
            if (row.shape != Entity.class && row.shape.isAssignableFrom(shape)
                    && (best == null || best.shape.isAssignableFrom(row.shape))) {
                best = row;
            }
        }
        if (best != null && best.shape == shape) {
            return named(best.name);
        }
        String parent = best != null ? best.name
                : LivingEntity.class.isAssignableFrom(shape) ? "CraftLivingEntity" : "CraftEntity";
        String name = "Craft" + shape.getSimpleName() + (TAKEN.contains(shape) ? "$Made" : "");
        return named(parent).child(PACKAGE + name, shape, type -> { });
    }

    // Gives the class a method that returns the entity as its own Minecraft class.
    private static void handle(ClassBuilder type, Row row) {
        if (row.handle.equals(NONE) || !minecraft()) {
            return;
        }
        ClassDesc own = ClassDesc.of(MINECRAFT + row.handle);
        type.withMethodBody("getHandle", MethodTypeDesc.of(own), ClassFile.ACC_PUBLIC,
                code -> code.aload(0).invokevirtual(CRAFT_ENTITY, "getHandle",
                        MethodTypeDesc.of(ClassDesc.of(MINECRAFT + "Entity"))).checkcast(own).areturn());
    }

    // Converts the variants of a species.
    private static synchronized Class<?> nested(String name) {
        return NESTED.computeIfAbsent(name, simple -> {
            String[] row = VARIANTS.get(simple);
            ClassDesc bukkit = ClassDesc.of(BUKKIT + row[1]);
            ClassDesc keyed = ClassDesc.of(Keyed.class.getName());
            byte[] bytes = ClassFile.of().build(ClassDesc.of(PACKAGE + simple), type -> type
                    .withFlags(ClassFile.ACC_PUBLIC | ClassFile.ACC_FINAL | ClassFile.ACC_SYNTHETIC)
                    .withMethodBody("bukkitToMinecraftHolder", MethodTypeDesc.of(HOLDER, bukkit),
                            ClassFile.ACC_PUBLIC | ClassFile.ACC_STATIC, code -> code.aload(0).loadConstant(row[2])
                                    .invokestatic(HOLDERS, "minecraft",
                                            MethodTypeDesc.of(HOLDER, keyed, ConstantDescs.CD_String)).areturn())
                    .withMethodBody("minecraftHolderToBukkit", MethodTypeDesc.of(bukkit, HOLDER),
                            ClassFile.ACC_PUBLIC | ClassFile.ACC_STATIC, code -> code.aload(0).loadConstant(bukkit)
                                    .invokestatic(HOLDERS, "bukkit",
                                            MethodTypeDesc.of(keyed, HOLDER, ConstantDescs.CD_Class))
                                    .checkcast(bukkit).areturn()));
            try {
                return MethodHandles.privateLookupIn(CraftEntity.class, MethodHandles.lookup()).defineClass(bytes);
            } catch (IllegalAccessException e) {
                throw new IllegalStateException("Cannot make the class " + simple, e);
            }
        });
    }
}
