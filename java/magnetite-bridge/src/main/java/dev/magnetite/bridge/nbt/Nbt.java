package dev.magnetite.bridge.nbt;

import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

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
