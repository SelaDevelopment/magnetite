package dev.magnetite.apigen;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

/** Writes one abstract base class per API interface. */
public final class ApiGen {

    // A base whose methods hand every call to one abstract forward method, instead of throwing.
    private static final String FORWARD_SUFFIX = ":forward";

    private ApiGen() {
    }

    /** Runs the generator. */
    public static void main(String[] args) throws Exception {
        if (args.length < 3) {
            throw new IllegalArgumentException("usage ApiGen outDir package iface=Name...");
        }
        Path packageDir = Path.of(args[0]).resolve(args[1].replace('.', '/'));
        Files.createDirectories(packageDir);
        ClassLoader loader = ApiGen.class.getClassLoader();
        for (int i = 2; i < args.length; i++) {
            String spec = args[i];
            int eq = spec.indexOf('=');
            if (eq <= 0 || eq == spec.length() - 1) {
                throw new IllegalArgumentException("bad spec " + spec);
            }
            Class<?> iface = Class.forName(spec.substring(0, eq), false, loader);
            String simpleName = spec.substring(eq + 1);
            boolean forward = simpleName.endsWith(FORWARD_SUFFIX);
            if (forward) {
                simpleName = simpleName.substring(0, simpleName.length() - FORWARD_SUFFIX.length());
            }
            BaseWriter writer = new BaseWriter(args[1], simpleName, iface, forward);
            write(packageDir.resolve(simpleName + ".java"), writer.write());
            System.out.println("apigen " + simpleName + " " + writer.methodCount() + " methods");
        }
        write(packageDir.resolve("package-info.java"), packageInfo(args[1]));
    }

    private static String packageInfo(String packageName) {
        return """
                /**
                 * Generated abstract bases for Bukkit and Paper interfaces. Do not edit.
                 * Every method without a default throws until Magnetite implements it, or in a
                 * forwarding base goes to its forward method.
                 */
                package %s;
                """.formatted(packageName);
    }

    private static void write(Path file, String content) throws IOException {
        Files.writeString(file, content, StandardCharsets.UTF_8);
    }
}
