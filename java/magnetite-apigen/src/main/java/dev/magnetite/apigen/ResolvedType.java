package dev.magnetite.apigen;

import java.lang.reflect.Array;
import java.lang.reflect.GenericArrayType;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.Type;
import java.lang.reflect.TypeVariable;
import java.lang.reflect.WildcardType;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.stream.Collectors;

/** A reflected type with the type variables of superinterfaces already substituted. */
sealed interface ResolvedType {

    /** Renders the type as Java source with fully qualified names. */
    String render();

    /** Returns the erasure. */
    Class<?> erasure();

    /** Resolves a reflected type against bindings. */
    static ResolvedType of(Type type, Map<TypeVariable<?>, ResolvedType> bindings) {
        return switch (type) {
            case Class<?> c when c.isArray() -> new ArrayOf(of(c.getComponentType(), bindings));
            case Class<?> c -> new Plain(c);
            case ParameterizedType p -> {
                ResolvedType owner = p.getOwnerType() instanceof ParameterizedType po ? of(po, bindings) : null;
                List<ResolvedType> args = new ArrayList<>();
                for (Type arg : p.getActualTypeArguments()) {
                    args.add(of(arg, bindings));
                }
                yield new Generic((Class<?>) p.getRawType(), owner, args);
            }
            case TypeVariable<?> v -> {
                ResolvedType bound = bindings.get(v);
                yield bound != null ? bound : new Variable(v, bindings);
            }
            case WildcardType w -> new Wildcard(all(w.getUpperBounds(), bindings), all(w.getLowerBounds(), bindings));
            case GenericArrayType g -> new ArrayOf(of(g.getGenericComponentType(), bindings));
            default -> throw new IllegalArgumentException("unknown type " + type);
        };
    }

    /** Resolves several reflected types. */
    static List<ResolvedType> all(Type[] types, Map<TypeVariable<?>, ResolvedType> bindings) {
        List<ResolvedType> out = new ArrayList<>(types.length);
        for (Type t : types) {
            out.add(of(t, bindings));
        }
        return out;
    }

    /** A class or primitive used without type arguments. */
    record Plain(Class<?> type) implements ResolvedType {
        @Override
        public String render() {
            return type.isPrimitive() ? type.getName() : type.getCanonicalName();
        }

        @Override
        public Class<?> erasure() {
            return type;
        }
    }

    /** A parameterized class. */
    record Generic(Class<?> raw, ResolvedType owner, List<ResolvedType> args) implements ResolvedType {
        @Override
        public String render() {
            String head = owner != null ? owner.render() + "." + raw.getSimpleName() : raw.getCanonicalName();
            if (args.isEmpty()) {
                return head;
            }
            return head + args.stream().map(ResolvedType::render).collect(Collectors.joining(", ", "<", ">"));
        }

        @Override
        public Class<?> erasure() {
            return raw;
        }
    }

    /** A method type variable. */
    record Variable(TypeVariable<?> variable, Map<TypeVariable<?>, ResolvedType> bindings) implements ResolvedType {
        @Override
        public String render() {
            return variable.getName();
        }

        @Override
        public Class<?> erasure() {
            Type[] bounds = variable.getBounds();
            return bounds.length == 0 ? Object.class : of(bounds[0], bindings).erasure();
        }
    }

    /** A wildcard argument. */
    record Wildcard(List<ResolvedType> upper, List<ResolvedType> lower) implements ResolvedType {
        @Override
        public String render() {
            if (!lower.isEmpty()) {
                return "? super " + lower.getFirst().render();
            }
            if (upper.isEmpty() || upper.getFirst().erasure() == Object.class && upper.getFirst() instanceof Plain) {
                return "?";
            }
            return "? extends " + upper.getFirst().render();
        }

        @Override
        public Class<?> erasure() {
            return upper.isEmpty() ? Object.class : upper.getFirst().erasure();
        }
    }

    /** An array type. */
    record ArrayOf(ResolvedType component) implements ResolvedType {
        @Override
        public String render() {
            return component.render() + "[]";
        }

        @Override
        public Class<?> erasure() {
            return Array.newInstance(component.erasure(), 0).getClass();
        }
    }
}
