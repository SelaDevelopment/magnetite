package dev.magnetite.oracle.tools;

import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;

/** Runs the dump tools a file names with their arguments, one per line, so vanilla starts once, then deletes the file. */
public final class BatchDump {
    private static final String PACKAGE = "dev.magnetite.oracle.tools.";

    private BatchDump() {}

    /** Entry point. */
    public static void run(String[] args) throws Exception {
        Path list = Path.of(args[0]);
        for (String line : Files.readAllLines(list)) {
            if (line.isBlank()) {
                continue;
            }
            String[] words = line.trim().split("\\s+");
            long start = System.nanoTime();
            Class<?> tool = new FreshTools().loadClass(PACKAGE + words[0]);
            tool.getMethod("run", String[].class).invoke(null, (Object) Arrays.copyOfRange(words, 1, words.length));
            String name = line.length() > 70 ? line.substring(0, 70) + "..." : line;
            DumpUtil.log("ran " + name + " in " + (System.nanoTime() - start) / 1_000_000 + " ms");
        }
        Files.delete(list);
    }

    /** Loads the tools anew, since each keeps its state in static fields. */
    private static final class FreshTools extends ClassLoader {
        FreshTools() {
            super(BatchDump.class.getClassLoader());
        }

        @Override
        protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
            if (!name.startsWith(PACKAGE)) {
                return super.loadClass(name, resolve);
            }
            synchronized (getClassLoadingLock(name)) {
                Class<?> loaded = findLoadedClass(name);
                return loaded != null ? loaded : define(name);
            }
        }

        private Class<?> define(String name) throws ClassNotFoundException {
            try (InputStream in = getParent().getResourceAsStream(name.replace('.', '/') + ".class")) {
                if (in == null) {
                    throw new ClassNotFoundException(name);
                }
                byte[] code = in.readAllBytes();
                return defineClass(name, code, 0, code.length);
            } catch (IOException e) {
                throw new ClassNotFoundException(name, e);
            }
        }
    }
}
