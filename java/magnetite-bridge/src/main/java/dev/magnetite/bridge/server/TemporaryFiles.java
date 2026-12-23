package dev.magnetite.bridge.server;

import java.io.IOException;
import java.nio.file.DirectoryStream;
import java.nio.file.FileVisitResult;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.SimpleFileVisitor;
import java.nio.file.attribute.BasicFileAttributes;
import java.util.logging.Level;
import java.util.logging.Logger;

/** The folders of temporary worlds. */
final class TemporaryFiles {

    /** How the folder of a temporary world starts. */
    static final String PREFIX = "temporary-";
    /** The namespace of temporary worlds. */
    static final String NAMESPACE = "magnetite";

    private TemporaryFiles() {
    }

    /** Deletes the temporary worlds an earlier run left in a level. Nothing may use them. */
    static void sweep(Path level) {
        Path namespace = level.resolve("dimensions").resolve(NAMESPACE);
        if (!Files.isDirectory(namespace)) {
            return;
        }
        try (DirectoryStream<Path> folders = Files.newDirectoryStream(namespace, PREFIX + "*")) {
            folders.forEach(TemporaryFiles::delete);
        } catch (IOException e) {
            warn(e);
        }
    }

    /** Deletes the folder of a closed temporary world. */
    static void delete(Path folder) {
        if (!folder.getFileName().toString().startsWith(PREFIX)
                || !folder.getParent().endsWith(Path.of("dimensions", NAMESPACE)) || !Files.isDirectory(folder)) {
            return;
        }
        try {
            remove(folder);
        } catch (IOException e) {
            warn(e);
        }
    }

    private static void warn(IOException e) {
        Logger.getLogger("Magnetite").log(Level.WARNING, "Could not delete a temporary world", e);
    }

    private static void remove(Path folder) throws IOException {
        Files.walkFileTree(folder, new SimpleFileVisitor<>() {
            @Override
            public FileVisitResult visitFile(Path file, BasicFileAttributes facts) throws IOException {
                Files.delete(file);
                return FileVisitResult.CONTINUE;
            }

            @Override
            public FileVisitResult postVisitDirectory(Path at, IOException failed) throws IOException {
                if (failed != null) {
                    throw failed;
                }
                Files.delete(at);
                return FileVisitResult.CONTINUE;
            }
        });
    }
}
