package dev.magnetite.bridge.server;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/** The folders of temporary worlds. */
class TemporaryFilesTest {

    private static Path world(Path namespace, String name) throws IOException {
        Path folder = namespace.resolve(name);
        Files.createDirectories(folder.resolve("region"));
        Files.writeString(folder.resolve("region/r.0.0.mca"), "chunk");
        return folder;
    }

    @Test
    void leftTemporaryWorldsGo(@TempDir Path level) throws IOException {
        Path namespace = level.resolve("dimensions/magnetite");
        Path left = world(namespace, "temporary-1");
        Path other = world(namespace, "arena");
        TemporaryFiles.sweep(level);
        assertFalse(Files.exists(left));
        assertTrue(Files.exists(other.resolve("region/r.0.0.mca")));
    }

    @Test
    void onlyTheClosedWorldGoes(@TempDir Path level) throws IOException {
        Path namespace = level.resolve("dimensions/magnetite");
        Path closed = world(namespace, "temporary-1");
        Path open = world(namespace, "temporary-2");
        TemporaryFiles.delete(closed);
        assertFalse(Files.exists(closed));
        assertTrue(Files.exists(open.resolve("region/r.0.0.mca")));
    }

    @Test
    void otherFoldersStay(@TempDir Path level) throws IOException {
        Path elsewhere = world(level.resolve("plugins/magnetite"), "temporary-1");
        Path named = world(level.resolve("dimensions/magnetite"), "arena");
        TemporaryFiles.delete(elsewhere);
        TemporaryFiles.delete(named);
        assertTrue(Files.exists(elsewhere));
        assertTrue(Files.exists(named));
    }
}
