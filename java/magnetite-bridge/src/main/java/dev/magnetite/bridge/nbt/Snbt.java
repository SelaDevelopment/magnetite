package dev.magnetite.bridge.nbt;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import org.jspecify.annotations.Nullable;

/** Writes NBT values as text with sorted keys. */
public final class Snbt {

    private static final Pattern PLAIN_KEY = Pattern.compile("[A-Za-z._]+[A-Za-z0-9._+-]*");
    private static final String INDENT = "    ";

    private final String gap;
    private final boolean lines;

    private Snbt(String gap, boolean lines) {
        this.gap = gap;
        this.lines = lines;
    }

    /** Writes a value without any spaces. */
    public static String compact(Object value) {
        return new Snbt("", false).write(value, "");
    }

    /** Writes a value with a space after every separator. */
    public static String spaced(Object value) {
        return new Snbt(" ", false).write(value, "");
    }

    /** Writes a value with one entry per line. */
    public static String pretty(Object value) {
        return new Snbt(" ", true).write(value, "");
    }

    /** Puts a text in quotes. */
    public static String quote(String text) {
        int twice = text.indexOf('"');
        int once = text.indexOf('\'');
        char mark = twice >= 0 && (once < 0 || twice < once) ? '\'' : '"';
        StringBuilder out = new StringBuilder().append(mark);
        for (char c : text.toCharArray()) {
            switch (c) {
                case '\n' -> out.append("\\n");
                case '\t' -> out.append("\\t");
                case '\r' -> out.append("\\r");
                case '\b' -> out.append("\\b");
                case '\f' -> out.append("\\f");
                default -> {
                    if (c == '\\' || c == mark) {
                        out.append('\\');
                    }
                    out.append(c);
                }
            }
        }
        return out.append(mark).toString();
    }

    private static String key(String name) {
        return PLAIN_KEY.matcher(name).matches() && !name.equalsIgnoreCase("true") && !name.equalsIgnoreCase("false")
                ? name : quote(name);
    }

    private String write(@Nullable Object value, String indent) {
        return switch (value) {
            case null -> "{}";
            case Boolean b -> b ? "1b" : "0b";
            case Byte b -> b + "b";
            case Short s -> s + "s";
            case Long l -> l + "L";
            case Float f -> f + "f";
            case Double d -> d + "d";
            case String s -> quote(s);
            case byte[] a -> {
                List<String> parts = new ArrayList<>();
                for (byte b : a) {
                    parts.add(b + "B");
                }
                yield array("B", parts);
            }
            case int[] a -> array("I", Arrays.stream(a).mapToObj(String::valueOf).toList());
            case long[] a -> array("L", Arrays.stream(a).mapToObj(l -> l + "L").toList());
            case List<?> list -> block("[", list.stream().map(v -> write(v, indent + INDENT)).toList(), "]", indent);
            case Map<?, ?> map -> {
                Map<String, Object> sorted = new TreeMap<>();
                map.forEach((name, v) -> sorted.put(String.valueOf(name), v));
                yield block("{", sorted.entrySet().stream()
                        .map(e -> key(e.getKey()) + ":" + gap + write(e.getValue(), indent + INDENT)).toList(), "}", indent);
            }
            default -> String.valueOf(value);
        };
    }

    private String array(String type, List<String> parts) {
        return "[" + type + ";" + (parts.isEmpty() ? "" : gap) + String.join("," + gap, parts) + "]";
    }

    private String block(String open, List<String> parts, String close, String indent) {
        if (!lines || parts.isEmpty()) {
            return open + String.join("," + gap, parts) + close;
        }
        String inner = indent + INDENT;
        return parts.stream().map(part -> inner + part).collect(Collectors.joining(",\n", open + "\n", "\n" + indent + close));
    }
}
