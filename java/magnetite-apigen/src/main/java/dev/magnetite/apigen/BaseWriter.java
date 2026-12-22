package dev.magnetite.apigen;

import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.lang.reflect.Parameter;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.Type;
import java.lang.reflect.TypeVariable;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.StringJoiner;

/** Emits the abstract base of one or more interfaces. */
final class BaseWriter {

    private static final Set<String> OBJECT_METHODS = Set.of("equals(java.lang.Object)", "hashCode()", "toString()");

    private final String packageName;
    private final String simpleName;
    private final String parent;
    private final List<Class<?>> ifaces;
    private final boolean forward;
    private final Map<Class<?>, Map<TypeVariable<?>, ResolvedType>> visited = new LinkedHashMap<>();
    private final Map<String, List<Declaration>> bySignature = new HashMap<>();
    private int methodCount;

    /** One method declaration seen from the root interface. */
    private record Declaration(Method method, Map<TypeVariable<?>, ResolvedType> bindings) {
        ResolvedType returnType() {
            return ResolvedType.of(method.getGenericReturnType(), bindings);
        }

        List<ResolvedType> parameterTypes() {
            return ResolvedType.all(method.getGenericParameterTypes(), bindings);
        }

        Class<?> owner() {
            return method.getDeclaringClass();
        }
    }

    /** The declaration to implement and every most specific declaration it must satisfy. */
    private record Pick(Declaration decl, List<Declaration> specific, boolean returnsSelf) {
    }

    BaseWriter(String packageName, String simpleName, String parent, List<Class<?>> ifaces, boolean forward) {
        this.parent = parent;
        for (Class<?> iface : ifaces) {
            if (!iface.isInterface()) {
                throw new IllegalArgumentException(iface + " is not an interface");
            }
            if (iface.getTypeParameters().length != 0) {
                throw new IllegalArgumentException(iface + " is generic, bases need a concrete interface");
            }
        }
        this.packageName = packageName;
        this.simpleName = simpleName;
        this.ifaces = ifaces;
        this.forward = forward;
    }

    int methodCount() {
        return methodCount;
    }

    String write() {
        ifaces.forEach(iface -> collect(iface, Map.of()));
        List<Pick> chosen = new ArrayList<>();
        for (Map.Entry<String, List<Declaration>> entry : bySignature.entrySet()) {
            if (OBJECT_METHODS.contains(entry.getKey())) {
                continue;
            }
            Pick pick = choose(entry.getKey(), entry.getValue());
            if (pick != null) {
                chosen.add(pick);
            }
        }
        chosen.sort(Comparator.comparing((Pick p) -> p.decl().method().getName())
                .thenComparing(p -> signature(p.decl())));
        methodCount = chosen.size();

        String typeName = ifaces.getFirst().getSimpleName();
        StringBuilder out = new StringBuilder();
        out.append("package ").append(packageName).append(";\n\n");
        out.append("/**\n");
        out.append(" * Generated base for ").append(typeName).append(". Do not edit.\n");
        if (forward) {
            out.append(" * Every abstract method hands its call to forward, like a dynamic proxy would.\n");
        } else {
            out.append(" * Every abstract method throws until Magnetite implements it.\n");
        }
        out.append(" */\n");
        out.append("@SuppressWarnings({\"deprecation\", \"removal\", \"rawtypes\", \"unchecked\"})\n");
        out.append("public abstract class ").append(simpleName)
                .append(parent.isEmpty() ? "" : " extends " + parent).append(" implements ")
                .append(String.join(", ", ifaces.stream().map(Class::getCanonicalName).toList())).append(" {\n\n");
        if (forward) {
            writeForwardTable(out, chosen);
        }
        out.append("    /** Creates the base. */\n");
        out.append("    protected ").append(simpleName).append("() {\n    }\n");
        if (forward) {
            out.append("\n");
            out.append("    /**\n");
            out.append("     * Handles one call of the interface.\n");
            out.append("     *\n");
            out.append("     * @param method the interface method\n");
            out.append("     * @param args the arguments, empty for none\n");
            out.append("     * @return the result, null for void\n");
            out.append("     */\n");
            out.append("    protected abstract Object forward(java.lang.reflect.Method method, Object[] args);\n");
        }
        for (int i = 0; i < chosen.size(); i++) {
            out.append('\n');
            writeMethod(out, typeName, chosen.get(i), forward ? i : -1);
        }
        out.append("}\n");
        return out.toString();
    }

    // The reflected method of every forwarded call.
    private static void writeForwardTable(StringBuilder out, List<Pick> chosen) {
        out.append("    private static final Object[] NO_ARGS = {};\n\n");
        out.append("    private static final java.lang.reflect.Method[] FORWARDED = {\n");
        for (Pick p : chosen) {
            Method m = p.decl().method();
            out.append("        lookUp(").append(m.getDeclaringClass().getCanonicalName()).append(".class, \"")
                    .append(m.getName()).append('"');
            for (Class<?> param : m.getParameterTypes()) {
                out.append(", ").append(param.getCanonicalName()).append(".class");
            }
            out.append("),\n");
        }
        out.append("    };\n\n");
        out.append("    private static java.lang.reflect.Method lookUp(Class<?> owner, String name, Class<?>... params) {\n");
        out.append("        try {\n");
        out.append("            return owner.getMethod(name, params);\n");
        out.append("        } catch (NoSuchMethodException e) {\n");
        out.append("            throw new IllegalStateException(\"the API lost \" + name, e);\n");
        out.append("        }\n");
        out.append("    }\n\n");
    }

    private void collect(Class<?> type, Map<TypeVariable<?>, ResolvedType> bindings) {
        if (visited.containsKey(type)) {
            return;
        }
        visited.put(type, bindings);
        for (Method m : type.getDeclaredMethods()) {
            int mod = m.getModifiers();
            if (Modifier.isStatic(mod) || Modifier.isPrivate(mod) || m.isSynthetic() || m.isBridge()) {
                continue;
            }
            Declaration d = new Declaration(m, bindings);
            bySignature.computeIfAbsent(signature(d), k -> new ArrayList<>()).add(d);
        }
        for (Type sup : type.getGenericInterfaces()) {
            switch (sup) {
                case ParameterizedType p -> {
                    Class<?> raw = (Class<?>) p.getRawType();
                    TypeVariable<?>[] vars = raw.getTypeParameters();
                    Type[] args = p.getActualTypeArguments();
                    Map<TypeVariable<?>, ResolvedType> next = new HashMap<>();
                    for (int i = 0; i < vars.length; i++) {
                        next.put(vars[i], ResolvedType.of(args[i], bindings));
                    }
                    collect(raw, next);
                }
                case Class<?> c -> {
                    // A raw superinterface erases its type variables.
                    Map<TypeVariable<?>, ResolvedType> raw = new HashMap<>();
                    for (TypeVariable<?> v : c.getTypeParameters()) {
                        raw.put(v, new ResolvedType.Plain(new ResolvedType.Variable(v, Map.of()).erasure()));
                    }
                    collect(c, raw);
                }
                default -> throw new IllegalStateException("unexpected superinterface " + sup);
            }
        }
    }

    private static String signature(Declaration d) {
        StringJoiner params = new StringJoiner(",", d.method().getName() + "(", ")");
        for (ResolvedType t : d.parameterTypes()) {
            params.add(t.erasure().getTypeName());
        }
        return params.toString();
    }

    private Pick choose(String signature, List<Declaration> all) {
        List<Declaration> specific = new ArrayList<>();
        for (Declaration d : all) {
            boolean overridden = false;
            for (Declaration other : all) {
                if (other.owner() != d.owner() && d.owner().isAssignableFrom(other.owner())) {
                    overridden = true;
                    break;
                }
            }
            if (!overridden) {
                specific.add(d);
            }
        }
        boolean anyAbstract = specific.stream().anyMatch(d -> !d.method().isDefault());
        if (!anyAbstract && specific.size() == 1) {
            return null;
        }
        if (!anyAbstract) {
            System.out.println("apigen warning " + simpleName + " inherits unrelated defaults for "
                    + signature + ", generating a throwing override");
        }
        for (Declaration candidate : specific) {
            Class<?> ret = candidate.returnType().erasure();
            boolean mostSpecific = true;
            for (Declaration other : specific) {
                if (!other.returnType().erasure().isAssignableFrom(ret)) {
                    mostSpecific = false;
                    break;
                }
            }
            if (mostSpecific) {
                return new Pick(candidate, specific, false);
            }
        }
        // The base itself is every one of its interfaces.
        if (specific.stream().allMatch(d -> ifaces.contains(d.returnType().erasure()))) {
            return new Pick(specific.getFirst(), specific, true);
        }
        throw new IllegalStateException("no return type substitutable for all of " + signature);
    }

    private static boolean checked(Class<?> exception) {
        return !RuntimeException.class.isAssignableFrom(exception) && !Error.class.isAssignableFrom(exception);
    }

    private static boolean allowedByAll(Class<?> exception, List<Declaration> specific) {
        for (Declaration other : specific) {
            boolean allowed = false;
            for (Class<?> declared : other.method().getExceptionTypes()) {
                if (declared.isAssignableFrom(exception)) {
                    allowed = true;
                    break;
                }
            }
            if (!allowed) {
                return false;
            }
        }
        return true;
    }

    private void writeMethod(StringBuilder out, String typeName, Pick pick, int forwardIndex) {
        Declaration d = pick.decl();
        Method m = d.method();
        out.append("    @Override\n");
        Deprecated deprecated = m.getAnnotation(Deprecated.class);
        if (deprecated != null) {
            out.append(deprecated.forRemoval() ? "    @Deprecated(forRemoval = true)\n" : "    @Deprecated\n");
        }
        out.append("    public ");
        TypeVariable<Method>[] typeParams = m.getTypeParameters();
        if (typeParams.length > 0) {
            StringJoiner tp = new StringJoiner(", ", "<", "> ");
            for (TypeVariable<Method> v : typeParams) {
                StringBuilder one = new StringBuilder(v.getName());
                List<ResolvedType> bounds = ResolvedType.all(v.getBounds(), d.bindings());
                List<String> rendered = new ArrayList<>();
                for (ResolvedType b : bounds) {
                    if (!(b instanceof ResolvedType.Plain p && p.type() == Object.class)) {
                        rendered.add(b.render());
                    }
                }
                if (!rendered.isEmpty()) {
                    one.append(" extends ").append(String.join(" & ", rendered));
                }
                tp.add(one);
            }
            out.append(tp);
        }
        String returns = pick.returnsSelf() ? simpleName : d.returnType().render();
        out.append(returns).append(' ').append(m.getName()).append('(');
        List<ResolvedType> params = d.parameterTypes();
        Parameter[] reflected = m.getParameters();
        for (int i = 0; i < params.size(); i++) {
            if (i > 0) {
                out.append(", ");
            }
            ResolvedType t = params.get(i);
            if (m.isVarArgs() && i == params.size() - 1 && t instanceof ResolvedType.ArrayOf array) {
                out.append(array.component().render()).append("...");
            } else {
                out.append(t.render());
            }
            String name = reflected[i].isNamePresent() ? reflected[i].getName() : "arg" + i;
            out.append(' ').append(name);
        }
        out.append(')');
        List<String> thrown = new ArrayList<>();
        for (ResolvedType t : ResolvedType.all(m.getGenericExceptionTypes(), d.bindings())) {
            if (checked(t.erasure()) && allowedByAll(t.erasure(), pick.specific())) {
                thrown.add(t.render());
            }
        }
        if (!thrown.isEmpty()) {
            out.append(" throws ").append(String.join(", ", thrown));
        }
        out.append(" {\n");
        if (forwardIndex >= 0) {
            writeForwardBody(out, d, returns, reflected, forwardIndex);
        } else {
            out.append("        throw new UnsupportedOperationException(\"Magnetite does not implement ")
                    .append(typeName).append('.').append(m.getName()).append(" yet\");\n");
        }
        out.append("    }\n");
    }

    private static void writeForwardBody(StringBuilder out, Declaration d, String returns, Parameter[] reflected,
            int index) {
        StringJoiner args = new StringJoiner(", ", "new Object[] {", "}");
        for (int i = 0; i < reflected.length; i++) {
            args.add(reflected[i].isNamePresent() ? reflected[i].getName() : "arg" + i);
        }
        String call = "forward(FORWARDED[" + index + "], " + (reflected.length == 0 ? "NO_ARGS" : args.toString())
                + ")";
        ResolvedType ret = d.returnType();
        Class<?> erased = ret.erasure();
        if (erased == void.class) {
            out.append("        ").append(call).append(";\n");
        } else if (erased == Object.class && ret instanceof ResolvedType.Plain) {
            out.append("        return ").append(call).append(";\n");
        } else {
            out.append("        return (").append(returns).append(") ").append(call).append(";\n");
        }
    }
}
