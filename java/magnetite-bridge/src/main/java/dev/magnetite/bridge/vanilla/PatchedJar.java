package dev.magnetite.bridge.vanilla;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.EnumSet;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.logging.Level;
import java.util.logging.Logger;
import java.util.zip.CRC32;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;
import org.jspecify.annotations.Nullable;

/** Keeps the changed Minecraft classes of a start in a jar for the next one. */
final class PatchedJar {

    /** Names the jar Rust puts on the class path once it exists. */
    static final String FILE = "magnetite.patched-classes";

    private static final String LIST = "magnetite-patched/";
    private static final String CLASS = "class ";
    private static final String GUARD = "guard ";

    /** The classes of the jar and the methods of entity classes that ask plugins. */
    record Content(Set<String> types, Map<String, Set<OwnMethod>> guarded) {
    }

    private PatchedJar() {
    }

    /** Reads what the jar on the class path holds. */
    static @Nullable Content read() {
        Path file = file();
        if (file == null) {
            return null;
        }
        try (InputStream in = PatchedJar.class.getClassLoader().getResourceAsStream(list(file))) {
            return in == null ? null : parse(new String(in.readAllBytes(), StandardCharsets.UTF_8));
        } catch (IOException e) {
            return null;
        }
    }

    /** Writes the jar for the next start on a thread of its own. */
    static void save(Map<String, byte[]> classes, Map<String, Set<OwnMethod>> guarded) {
        Path file = file();
        if (file == null || classes.isEmpty()) {
            return;
        }
        Thread writer = new Thread(() -> {
            try {
                write(file, classes, guarded);
            } catch (IOException e) {
                Logger.getLogger("Magnetite").log(Level.WARNING, "Could not write " + file, e);
            }
        }, "Patched classes writer");
        writer.setDaemon(true);
        writer.start();
    }

    static void write(Path file, Map<String, byte[]> classes, Map<String, Set<OwnMethod>> guarded)
            throws IOException {
        Files.createDirectories(file.toAbsolutePath().getParent());
        Path part = file.resolveSibling(file.getFileName() + ".part");
        StringBuilder list = new StringBuilder();
        Map<String, byte[]> sorted = new TreeMap<>(classes);
        sorted.keySet().forEach(type -> list.append(CLASS).append(type).append('\n'));
        new TreeMap<>(guarded).forEach((type, methods) -> {
            list.append(GUARD).append(type);
            methods.stream().sorted().forEach(method -> list.append(' ').append(method.name()));
            list.append('\n');
        });
        try (OutputStream out = Files.newOutputStream(part); ZipOutputStream zip = new ZipOutputStream(out)) {
            zip.setMethod(ZipOutputStream.STORED);
            put(zip, list(file), list.toString().getBytes(StandardCharsets.UTF_8));
            for (Map.Entry<String, byte[]> type : sorted.entrySet()) {
                put(zip, type.getKey() + ".class", type.getValue());
            }
        }
        Files.move(part, file, StandardCopyOption.REPLACE_EXISTING);
    }

    private static void put(ZipOutputStream zip, String name, byte[] bytes) throws IOException {
        ZipEntry entry = new ZipEntry(name);
        CRC32 crc = new CRC32();
        crc.update(bytes);
        entry.setSize(bytes.length);
        entry.setCrc(crc.getValue());
        zip.putNextEntry(entry);
        zip.write(bytes);
        zip.closeEntry();
    }

    static Content parse(String text) {
        Content content = new Content(new HashSet<>(), new HashMap<>());
        for (String line : List.of(text.split("\n"))) {
            if (line.startsWith(CLASS)) {
                content.types().add(line.substring(CLASS.length()));
            } else if (line.startsWith(GUARD)) {
                String[] words = line.substring(GUARD.length()).split(" ");
                Set<OwnMethod> methods = EnumSet.noneOf(OwnMethod.class);
                for (int i = 1; i < words.length; i++) {
                    methods.add(OwnMethod.valueOf(words[i]));
                }
                content.guarded().put(words[0], methods);
            }
        }
        return content;
    }

    // The entry carries the name of its jar.
    static String list(Path file) {
        return LIST + file.getFileName();
    }

    private static @Nullable Path file() {
        String name = System.getProperty(FILE);
        return name == null ? null : Path.of(name);
    }
}
