package dev.magnetite.bridge.vanilla;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.lang.classfile.AccessFlags;
import java.lang.classfile.Attributes;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.FieldModel;
import java.lang.classfile.MethodModel;
import java.lang.classfile.constantpool.ClassEntry;
import java.lang.classfile.constantpool.FieldRefEntry;
import java.lang.classfile.constantpool.MemberRefEntry;
import java.lang.classfile.constantpool.PoolEntry;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.Collection;
import java.util.EnumSet;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.function.Function;
import java.util.logging.Level;
import java.util.logging.Logger;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;
import org.jspecify.annotations.Nullable;

/** Finds the hidden Minecraft classes and members plugins name. */
final class PluginAccess {

    private static final String JAVA = "java/";
    private static final String ENTITY = "net/minecraft/world/entity/Entity";
    private static final int HIDDEN = ClassFile.ACC_PRIVATE | ClassFile.ACC_PROTECTED;

    /** A member as plugin code names it. */
    private record Member(String owner, String name, String type, boolean field) {
    }

    private final String prefix;
    private final byte[] mark;
    private final Function<String, byte @Nullable []> source;
    private final Map<String, Optional<ClassModel>> models = new HashMap<>();
    private final Set<String> types = new HashSet<>();
    private final Set<Member> members = new HashSet<>();
    // Plugin classes with a parent.
    private final Map<String, ClassModel> children = new HashMap<>();

    /** Looks for classes below a package. */
    PluginAccess(String prefix, Function<String, byte @Nullable []> source) {
        this.prefix = prefix;
        this.mark = prefix.getBytes(StandardCharsets.UTF_8);
        this.source = source;
    }

    /** Opens what the plugin jars name and returns the guarded methods of entity classes. */
    static Map<String, Set<OwnMethod>> open(ClassPatch patch, Collection<File> jars) {
        PluginAccess access = new PluginAccess("net/minecraft/", ClassPatch::read);
        jars.parallelStream().map(PluginAccess::scanned).toList().forEach(access::take);
        access.hidden().forEach((type, opened) -> patch.add(type, original -> publish(original, opened)));
        Map<String, Set<OwnMethod>> guarded = access.guarded(ENTITY);
        guarded.forEach((type, methods) -> patch.add(type, original -> OwnMethod.guard(original, methods)));
        // Only mobs strike.
        if (guarded.values().stream().anyMatch(methods -> methods.contains(OwnMethod.ATTACK))) {
            patch.add(OwnMethod.NAVIGATION, OwnMethod::navigation);
        }
        return guarded;
    }

    private static PluginAccess scanned(File jar) {
        PluginAccess access = new PluginAccess("net/minecraft/", ClassPatch::read);
        try (InputStream in = Files.newInputStream(jar.toPath())) {
            access.scanJar(in);
        } catch (IOException | IllegalArgumentException e) {
            Logger.getLogger("Magnetite").log(Level.WARNING, "Could not look for Minecraft members in " + jar, e);
        }
        return access;
    }

    private void take(PluginAccess other) {
        types.addAll(other.types);
        members.addAll(other.members);
        children.putAll(other.children);
    }

    // Jars inside the jar hold the code for single versions.
    private void scanJar(InputStream in) throws IOException {
        ZipInputStream zip = new ZipInputStream(in);
        for (ZipEntry entry = zip.getNextEntry(); entry != null; entry = zip.getNextEntry()) {
            String name = entry.getName().toLowerCase(Locale.ROOT);
            if (name.endsWith(".class")) {
                scan(zip.readAllBytes());
            } else if (name.endsWith(".jar")) {
                scanJar(new ByteArrayInputStream(zip.readAllBytes()));
            }
        }
    }

    /** Notes what one plugin class names. */
    void scan(byte[] bytes) {
        if (!mentions(bytes)) {
            return;
        }
        ClassModel model;
        try {
            model = ClassFile.of().parse(bytes);
        } catch (IllegalArgumentException e) {
            return;
        }
        model.superclass().filter(up -> !up.asInternalName().startsWith(JAVA))
                .ifPresent(up -> children.put(model.thisClass().asInternalName(), model));
        for (PoolEntry entry : model.constantPool()) {
            if (entry instanceof ClassEntry type && type.asInternalName().startsWith(prefix)) {
                types.add(type.asInternalName());
            } else if (entry instanceof MemberRefEntry ref && !ref.owner().asInternalName().startsWith(JAVA)) {
                members.add(new Member(ref.owner().asInternalName(), ref.name().stringValue(),
                        ref.type().stringValue(), ref instanceof FieldRefEntry));
            }
        }
    }

    private boolean mentions(byte[] bytes) {
        int last = bytes.length - mark.length;
        for (int i = 0; i <= last; i++) {
            int n = 0;
            while (n < mark.length && bytes[i + n] == mark[n]) {
                n++;
            }
            if (n == mark.length) {
                return true;
            }
        }
        return false;
    }

    /** Returns the classes to open. */
    Map<String, Set<String>> hidden() {
        Map<String, Set<String>> out = new HashMap<>();
        for (String type : types) {
            model(type).filter(m -> (m.flags().flagsMask() & ClassFile.ACC_PUBLIC) == 0)
                    .ifPresent(m -> out.computeIfAbsent(type, t -> new HashSet<>()));
        }
        for (Member member : members) {
            String owner = declaring(member.owner(), member, new HashSet<>());
            if (owner != null) {
                out.computeIfAbsent(owner, t -> new HashSet<>()).add(member.name() + member.type());
            }
        }
        return out;
    }

    /** Returns the methods that plugin classes replace by the parent of a base class that has them. */
    Map<String, Set<OwnMethod>> guarded(String base) {
        Map<String, Set<OwnMethod>> out = new HashMap<>();
        out.computeIfAbsent(base, type -> EnumSet.noneOf(OwnMethod.class)).add(OwnMethod.TICK);
        for (ClassModel child : children.values()) {
            List<ClassModel> parents = parents(child, base);
            for (OwnMethod method : parents.isEmpty() ? new OwnMethod[0] : OwnMethod.values()) {
                Member member = new Member("", method.method, method.type, false);
                if (!method.guarded || !method.always() && flags(child, member) < 0) {
                    continue;
                }
                parents.stream().filter(parent -> flags(parent, member) >= 0).findFirst()
                        .ifPresent(parent -> out.computeIfAbsent(parent.thisClass().asInternalName(),
                                type -> EnumSet.noneOf(OwnMethod.class)).add(method));
            }
        }
        return out;
    }

    // The Minecraft parents of a plugin class up to a base class. Empty for other classes.
    private List<ClassModel> parents(ClassModel child, String base) {
        List<ClassModel> out = new ArrayList<>();
        ClassModel at = child;
        Set<ClassModel> seen = new HashSet<>();
        // A broken jar may hold a class that is its own parent.
        while (at != null && seen.add(at)) {
            String type = at.superclass().map(ClassEntry::asInternalName).orElse("");
            boolean game = type.startsWith(prefix);
            at = game ? model(type).orElse(null) : children.get(type);
            if (game && at != null) {
                out.add(at);
            }
            if (type.equals(base)) {
                return out;
            }
        }
        return List.of();
    }

    // The class or parent that declares a member.
    private @Nullable String declaring(String type, Member member, Set<String> seen) {
        if (!seen.add(type)) {
            return null;
        }
        boolean plugin = !type.startsWith(prefix);
        ClassModel model = plugin ? children.get(type) : model(type).orElse(null);
        if (model == null) {
            return null;
        }
        int flags = flags(model, member);
        if (flags >= 0) {
            return !plugin && (flags & ClassFile.ACC_PUBLIC) == 0 ? type : null;
        }
        String found = model.superclass().map(up -> declaring(up.asInternalName(), member, seen)).orElse(null);
        for (ClassEntry up : model.interfaces()) {
            if (found == null) {
                found = declaring(up.asInternalName(), member, seen);
            }
        }
        return found;
    }

    private static int flags(ClassModel model, Member member) {
        if (member.field()) {
            for (FieldModel field : model.fields()) {
                if (field.fieldName().equalsString(member.name()) && field.fieldType().equalsString(member.type())) {
                    return field.flags().flagsMask();
                }
            }
            return -1;
        }
        for (MethodModel method : model.methods()) {
            if (method.methodName().equalsString(member.name()) && method.methodType().equalsString(member.type())) {
                return method.flags().flagsMask();
            }
        }
        return -1;
    }

    private Optional<ClassModel> model(String type) {
        return models.computeIfAbsent(type, name -> {
            byte[] bytes = source.apply(name);
            return bytes == null ? Optional.empty() : Optional.of(ClassFile.of().parse(bytes));
        });
    }

    /** Returns a class made public with some members. */
    static byte[] publish(byte[] original, Set<String> opened) {
        ClassModel model = ClassFile.of().parse(original);
        boolean record = model.findAttribute(Attributes.record()).isPresent();
        ClassTransform change = (builder, element) -> {
            switch (element) {
                case AccessFlags flags -> builder.withFlags(flags.flagsMask() | ClassFile.ACC_PUBLIC);
                case FieldModel field when opened.contains(
                        field.fieldName().stringValue() + field.fieldType().stringValue()) ->
                        builder.transformField(field, (out, part) -> {
                            if (part instanceof AccessFlags flags) {
                                // Plugins also write the fields of an object.
                                boolean fixed = record || (flags.flagsMask() & ClassFile.ACC_STATIC) != 0;
                                out.withFlags(open(flags.flagsMask()) & ~(fixed ? 0 : ClassFile.ACC_FINAL));
                            } else {
                                out.with(part);
                            }
                        });
                case MethodModel method when opened.contains(
                        method.methodName().stringValue() + method.methodType().stringValue()) ->
                        builder.transformMethod(method, (out, part) -> {
                            if (part instanceof AccessFlags flags) {
                                out.withFlags(open(flags.flagsMask()));
                            } else {
                                out.with(part);
                            }
                        });
                default -> builder.with(element);
            }
        };
        return ClassFile.of().transformClass(model, change);
    }

    private static int open(int flags) {
        return flags & ~HIDDEN | ClassFile.ACC_PUBLIC;
    }
}
