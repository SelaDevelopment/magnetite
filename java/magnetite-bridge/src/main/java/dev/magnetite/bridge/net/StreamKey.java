package dev.magnetite.bridge.net;

import java.lang.reflect.Field;
import java.lang.reflect.InaccessibleObjectException;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.List;
import javax.crypto.Cipher;
import javax.crypto.SecretKey;
import javax.crypto.spec.IvParameterSpec;
import org.jspecify.annotations.Nullable;

/** What encrypts one direction of a connection. */
public record StreamKey(boolean forClient, byte[] key, byte[] iv) {

    private static final int LENGTH = 16;
    private static final String ALGORITHM = "AES/CFB8/NoPadding";

    /** The object fields a class and its parents declare. */
    private static final ClassValue<List<Field>> FIELDS = new ClassValue<>() {
        @Override
        protected List<Field> computeValue(Class<?> type) {
            List<Field> out = new ArrayList<>();
            try {
                for (Class<?> c = type; c != null && !isLibrary(c); c = c.getSuperclass()) {
                    for (Field field : c.getDeclaredFields()) {
                        boolean holds = field.getType() == Cipher.class || !isLibrary(field.getType());
                        if (holds && !Modifier.isStatic(field.getModifiers()) && field.trySetAccessible()) {
                            out.add(field);
                        }
                    }
                }
            } catch (LinkageError e) {
                // A field names a class the plugin does not bring.
            }
            return List.copyOf(out);
        }
    };

    /** Checks the lengths. */
    public StreamKey {
        if (key.length != LENGTH || iv.length != LENGTH) {
            throw new IllegalArgumentException("The key and the first register of a stream take 16 bytes each");
        }
        key = key.clone();
        iv = iv.clone();
    }

    /** Makes the key of one direction. */
    public static StreamKey of(boolean forClient, SecretKey key, IvParameterSpec iv) {
        byte[] bytes = key.getEncoded();
        if (bytes == null) {
            throw new IllegalArgumentException("The bytes of the key cannot be read");
        }
        return new StreamKey(forClient, bytes, iv.getIV());
    }

    /** Reads the key and the state of a cipher. */
    public static StreamKey of(boolean forClient, Cipher cipher) {
        if (!ALGORITHM.equalsIgnoreCase(cipher.getAlgorithm())) {
            throw new IllegalArgumentException("Connections use " + ALGORITHM + " and not " + cipher.getAlgorithm());
        }
        try {
            Object mode = read(read(read(cipher, "spi"), "core"), "cipher");
            return new StreamKey(forClient, (byte[]) read(read(mode, "embeddedCipher"), "lastKey"),
                    (byte[]) read(mode, "register"));
        } catch (ReflectiveOperationException | InaccessibleObjectException e) {
            throw new IllegalArgumentException("The key of the cipher cannot be read", e);
        }
    }

    /** Finds the ciphers a handler of a plugin works with. */
    static List<StreamKey> in(Object handler) {
        List<StreamKey> out = new ArrayList<>(0);
        for (Object part : parts(handler)) {
            if (part instanceof Cipher cipher) {
                add(out, cipher);
            } else {
                parts(part).forEach(inner -> {
                    if (inner instanceof Cipher cipher) {
                        add(out, cipher);
                    }
                });
            }
        }
        return out;
    }

    private static void add(List<StreamKey> out, Cipher cipher) {
        if (!ALGORITHM.equalsIgnoreCase(cipher.getAlgorithm())) {
            return;
        }
        int mode;
        try {
            mode = (int) read(cipher, "opmode");
        } catch (ReflectiveOperationException | InaccessibleObjectException e) {
            throw new IllegalArgumentException("The mode of the cipher cannot be read", e);
        }
        if (mode == Cipher.ENCRYPT_MODE || mode == Cipher.DECRYPT_MODE) {
            out.add(of(mode == Cipher.ENCRYPT_MODE, cipher));
        }
    }

    private static List<Object> parts(Object owner) {
        List<Object> out = new ArrayList<>(0);
        for (Field field : FIELDS.get(owner.getClass())) {
            try {
                Object value = field.get(owner);
                if (value != null) {
                    out.add(value);
                }
            } catch (IllegalAccessException e) {
                throw new IllegalStateException(e);
            }
        }
        return out;
    }

    // Tells whether a type can hold no cipher of a plugin.
    private static boolean isLibrary(Class<?> type) {
        String name = type.getName();
        return type.isPrimitive() || type.isArray() || type.isEnum() || name.startsWith("java.")
                || name.startsWith("javax.") || name.startsWith("io.netty.") || name.startsWith("org.bukkit.");
    }

    private static Object read(@Nullable Object owner, String name) throws ReflectiveOperationException {
        for (Class<?> c = owner == null ? null : owner.getClass(); c != null; c = c.getSuperclass()) {
            for (Field field : c.getDeclaredFields()) {
                if (field.getName().equals(name)) {
                    field.setAccessible(true);
                    Object value = field.get(owner);
                    if (value != null) {
                        return value;
                    }
                }
            }
        }
        throw new NoSuchFieldException(name);
    }
}
