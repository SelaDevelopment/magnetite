package dev.magnetite.bridge;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.logging.Level;
import java.util.logging.Logger;

/** Checks the class archive this JVM started with. */
final class ClassArchive {

    private static final String PROPERTY = "magnetite.class-archive";

    private ClassArchive() {
    }

    /** Deletes an archive the JVM refused so the next start makes a new one. */
    static void check() {
        String file = System.getProperty(PROPERTY);
        if (file == null || System.getProperty("java.vm.info", "").contains("sharing")) {
            return;
        }
        try {
            Files.deleteIfExists(Path.of(file));
        } catch (IOException e) {
            Logger.getLogger("Magnetite").log(Level.FINE, "Could not delete the class archive", e);
        }
    }
}
