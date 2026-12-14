package dev.magnetite.bridge.nbt;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.IntStream;
import java.util.zip.GZIPInputStream;
import java.util.zip.GZIPOutputStream;
import org.jspecify.annotations.Nullable;

/** NBT values as plain Java objects and the nameless network format Rust speaks. */
public final class Nbt {

    private Nbt() {
    }

    /** Creates an empty compound. */
    public static Map<String, Object> compound() {
        return new LinkedHashMap<>();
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
        return id == 0 ? compound() : read(in, id);
    }

    /** Decodes a root compound. */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> decodeCompound(byte[] bytes) {
        return decode(bytes) instanceof Map<?, ?> m ? (Map<String, Object>) m : compound();
    }

    /** Writes a compound as a gzip file with an empty root name. */
    public static byte[] compress(Map<String, Object> tag) {
        byte[] plain = encode(tag);
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        try (DataOutputStream out = new DataOutputStream(new GZIPOutputStream(bytes))) {
            out.writeByte(plain[0]);
            out.writeShort(0);
            out.write(plain, 1, plain.length - 1);
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
        return bytes.toByteArray();
    }

    /** Reads a compound from a gzip file, whatever its root is called. */
    public static Map<String, Object> decompress(byte[] data) {
        try (DataInputStream in = new DataInputStream(new GZIPInputStream(new ByteArrayInputStream(data)))) {
            int id = in.readUnsignedByte();
            in.skipNBytes(in.readUnsignedShort());
            byte[] body = in.readAllBytes();
            byte[] plain = new byte[body.length + 1];
            plain[0] = (byte) id;
            System.arraycopy(body, 0, plain, 1, body.length);
            return decodeCompound(plain);
        } catch (IOException e) {
            throw new IllegalArgumentException("The data is not compressed NBT", e);
        }
    }

    /** Tells whether two values are the same, compounds in any order. */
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
                int id = list.isEmpty() ? 0 : idOf(list.get(0));
                out.writeByte(id);
                out.writeInt(list.size());
                for (Object e : list) {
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

    private static void writeString(DataOutputStream out, String s) throws IOException {
        byte[] b = s.getBytes(StandardCharsets.UTF_8);
        out.writeShort(b.length);
        out.write(b);
    }

    private static String readString(ByteBuffer in) {
        byte[] b = new byte[in.getShort() & 0xFFFF];
        in.get(b);
        return new String(b, StandardCharsets.UTF_8);
    }

    private static Object read(ByteBuffer in, int id) {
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
                byte[] a = new byte[in.getInt()];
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
                    list.add(read(in, type));
                }
                return list;
            }
            case 10: {
                Map<String, Object> map = compound();
                for (int t = in.get(); t != 0; t = in.get()) {
                    String key = readString(in);
                    map.put(key, read(in, t));
                }
                return map;
            }
            case 11: {
                int[] a = new int[in.getInt()];
                for (int i = 0; i < a.length; i++) {
                    a[i] = in.getInt();
                }
                return a;
            }
            case 12: {
                long[] a = new long[in.getInt()];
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
