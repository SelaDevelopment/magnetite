package dev.magnetite.bridge.nbt;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.UTFDataFormatException;
import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.logging.Level;
import java.util.logging.Logger;
import java.util.stream.IntStream;
import java.util.zip.GZIPInputStream;
import java.util.zip.GZIPOutputStream;
import org.jspecify.annotations.Nullable;

/** NBT values as plain Java objects and the nameless network format Rust speaks. */
public final class Nbt {

    // Values may not lie deeper than this in each other.
    private static final int MAX_DEPTH = 512;

    private Nbt() {
    }

    /** Creates an empty compound. */
    public static Map<String, Object> compound() {
        return new LinkedHashMap<>();
    }

    /** Writes a uuid the way saved entities do. */
    public static int[] uuid(UUID id) {
        long high = id.getMostSignificantBits();
        long low = id.getLeastSignificantBits();
        return new int[] {(int) (high >> 32), (int) high, (int) (low >> 32), (int) low};
    }

    /** Encodes a value as a nameless root tag. */
    public static byte[] encode(Object value) {
        try {
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            DataOutputStream out = new DataOutputStream(bytes);
            out.writeByte(idOf(value));
            write(out, value);
            return bytes.toByteArray();
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
    }

    /** Decodes a nameless root tag. */
    public static Object decode(byte[] bytes) {
        if (bytes.length == 0) {
            return compound();
        }
        ByteBuffer in = ByteBuffer.wrap(bytes);
        int id = in.get();
        return id == 0 ? compound() : read(in, id, 0);
    }

    /** Decodes a root compound. */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> decodeCompound(byte[] bytes) {
        return decode(bytes) instanceof Map<?, ?> m ? (Map<String, Object>) m : compound();
    }

    /** Writes a compound as a file with an empty root name. */
    public static byte[] encodeFile(Map<String, Object> tag) {
        byte[] plain = encode(tag);
        byte[] out = new byte[plain.length + Short.BYTES];
        out[0] = plain[0];
        System.arraycopy(plain, 1, out, 1 + Short.BYTES, plain.length - 1);
        return out;
    }

    /** Reads a compound from a file with a root name. */
    public static Map<String, Object> decodeFile(byte[] data) {
        ByteBuffer in = ByteBuffer.wrap(data);
        byte id = in.get();
        int name = Short.toUnsignedInt(in.getShort());
        in.position(in.position() + name);
        byte[] plain = new byte[in.remaining() + 1];
        plain[0] = id;
        in.get(plain, 1, plain.length - 1);
        return decodeCompound(plain);
    }

    /** Writes a compound as a gzip file with an empty root name. */
    public static byte[] compress(Map<String, Object> tag) {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        try (GZIPOutputStream out = new GZIPOutputStream(bytes)) {
            out.write(encodeFile(tag));
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
        return bytes.toByteArray();
    }

    /** Reads a compound from a gzip file. */
    public static Map<String, Object> decompress(byte[] data) {
        try (GZIPInputStream in = new GZIPInputStream(new ByteArrayInputStream(data))) {
            return decodeFile(in.readAllBytes());
        } catch (IOException e) {
            throw new IllegalArgumentException("The data is not compressed NBT", e);
        }
    }

    /** Tells whether two values are the same. */
    public static boolean same(@Nullable Object a, @Nullable Object b) {
        if (a == b) {
            return true;
        }
        if (a instanceof Map<?, ?> m && b instanceof Map<?, ?> n) {
            return m.size() == n.size()
                    && m.entrySet().stream().allMatch(e -> same(e.getValue(), n.get(e.getKey())));
        }
        if (a instanceof List<?> l && b instanceof List<?> k) {
            return l.size() == k.size() && IntStream.range(0, l.size()).allMatch(i -> same(l.get(i), k.get(i)));
        }
        return a != null && b != null && Arrays.equals(encode(a), encode(b));
    }

    /** A hash that is equal for values that are the same. */
    public static int hash(@Nullable Object value) {
        return switch (value) {
            case null -> 0;
            case Map<?, ?> m -> m.entrySet().stream().mapToInt(e -> e.getKey().hashCode() ^ hash(e.getValue())).sum();
            case List<?> l -> l.stream().mapToInt(Nbt::hash).reduce(1, (h, v) -> 31 * h + v);
            default -> Arrays.hashCode(encode(value));
        };
    }

    private static int idOf(Object v) {
        if (v instanceof Byte || v instanceof Boolean) {
            return 1;
        } else if (v instanceof Short) {
            return 2;
        } else if (v instanceof Integer) {
            return 3;
        } else if (v instanceof Long) {
            return 4;
        } else if (v instanceof Float) {
            return 5;
        } else if (v instanceof Double) {
            return 6;
        } else if (v instanceof byte[]) {
            return 7;
        } else if (v instanceof String) {
            return 8;
        } else if (v instanceof List<?>) {
            return 9;
        } else if (v instanceof Map<?, ?>) {
            return 10;
        } else if (v instanceof int[]) {
            return 11;
        } else if (v instanceof long[]) {
            return 12;
        }
        throw new IllegalArgumentException("Not an NBT value " + v);
    }

    private static void write(DataOutputStream out, Object v) throws IOException {
        switch (v) {
            case Boolean b -> out.writeByte(b ? 1 : 0);
            case Byte b -> out.writeByte(b);
            case Short s -> out.writeShort(s);
            case Integer i -> out.writeInt(i);
            case Long l -> out.writeLong(l);
            case Float f -> out.writeFloat(f);
            case Double d -> out.writeDouble(d);
            case byte[] a -> {
                out.writeInt(a.length);
                out.write(a);
            }
            case String s -> writeString(out, s);
            case int[] a -> {
                out.writeInt(a.length);
                for (int i : a) {
                    out.writeInt(i);
                }
            }
            case long[] a -> {
                out.writeInt(a.length);
                for (long l : a) {
                    out.writeLong(l);
                }
            }
            case List<?> list -> {
                List<?> held = oneKind(list);
                out.writeByte(held.isEmpty() ? 0 : idOf(held.get(0)));
                out.writeInt(held.size());
                for (Object e : held) {
                    write(out, e);
                }
            }
            case Map<?, ?> map -> {
                for (Map.Entry<?, ?> e : map.entrySet()) {
                    if (e.getValue() == null) {
                        continue;
                    }
                    out.writeByte(idOf(e.getValue()));
                    writeString(out, (String) e.getKey());
                    write(out, e.getValue());
                }
                out.writeByte(0);
            }
            default -> throw new IllegalArgumentException("Not an NBT value " + v);
        }
    }

    // A list of several types holds compounds with one unnamed entry.
    private static List<?> oneKind(List<?> list) {
        if (list.stream().mapToInt(Nbt::idOf).distinct().count() <= 1 && list.stream().noneMatch(Nbt::isWrapper)) {
            return list;
        }
        return list.stream().map(v -> v instanceof Map<?, ?> && !isWrapper(v) ? v : Map.of("", v)).toList();
    }

    private static boolean isWrapper(Object value) {
        return value instanceof Map<?, ?> map && map.size() == 1 && map.containsKey("");
    }

    // Saved texts end at 65535 bytes and a longer one becomes empty.
    private static void writeString(DataOutputStream out, String s) throws IOException {
        try {
            out.writeUTF(s);
        } catch (UTFDataFormatException e) {
            Logger.getLogger("Magnetite").log(Level.WARNING, "A text of " + s.length()
                    + " characters is too long for saved data and becomes empty", e);
            out.writeUTF("");
        }
    }

    private static String readString(ByteBuffer in) {
        int start = in.position();
        byte[] text = new byte[in.getShort() & 0xFFFF];
        in.get(text);
        for (byte b : text) {
            if (b <= 0) {
                return readWide(in, start, text.length + Short.BYTES);
            }
        }
        return new String(text, StandardCharsets.US_ASCII);
    }

    // A text with other characters than plain ones in the form Java saves.
    private static String readWide(ByteBuffer in, int start, int length) {
        byte[] whole = new byte[length];
        in.get(start, whole);
        try {
            return new DataInputStream(new ByteArrayInputStream(whole)).readUTF();
        } catch (UTFDataFormatException e) {
            return readPlain(ByteBuffer.wrap(whole, Short.BYTES, length - Short.BYTES), e);
        } catch (IOException e) {
            throw new IllegalArgumentException("The text does not read", e);
        }
    }

    // Earlier versions saved wide characters as plain UTF-8.
    private static String readPlain(ByteBuffer text, IOException other) {
        try {
            return StandardCharsets.UTF_8.newDecoder().decode(text).toString();
        } catch (CharacterCodingException e) {
            throw new IllegalArgumentException("The text does not read", other);
        }
    }

    // The length of an array whose values are really there.
    private static int length(ByteBuffer in, int width) {
        int length = in.getInt();
        if (length < 0 || length > in.remaining() / width) {
            throw new IllegalArgumentException("Bad length " + length);
        }
        return length;
    }

    private static Object read(ByteBuffer in, int id, int depth) {
        if (depth > MAX_DEPTH) {
            throw new IllegalArgumentException("The data nests too deep");
        }
        switch (id) {
            case 1:
                return in.get();
            case 2:
                return in.getShort();
            case 3:
                return in.getInt();
            case 4:
                return in.getLong();
            case 5:
                return in.getFloat();
            case 6:
                return in.getDouble();
            case 7: {
                byte[] a = new byte[length(in, Byte.BYTES)];
                in.get(a);
                return a;
            }
            case 8:
                return readString(in);
            case 9: {
                int type = in.get();
                int n = in.getInt();
                List<Object> list = new ArrayList<>();
                for (int i = 0; i < n; i++) {
                    Object element = read(in, type, depth + 1);
                    list.add(isWrapper(element) ? ((Map<?, ?>) element).get("") : element);
                }
                return list;
            }
            case 10: {
                Map<String, Object> map = compound();
                for (int t = in.get(); t != 0; t = in.get()) {
                    String key = readString(in);
                    map.put(key, read(in, t, depth + 1));
                }
                return map;
            }
            case 11: {
                int[] a = new int[length(in, Integer.BYTES)];
                for (int i = 0; i < a.length; i++) {
                    a[i] = in.getInt();
                }
                return a;
            }
            case 12: {
                long[] a = new long[length(in, Long.BYTES)];
                for (int i = 0; i < a.length; i++) {
                    a[i] = in.getLong();
                }
                return a;
            }
            default:
                throw new IllegalArgumentException("Bad tag id " + id);
        }
    }
}
