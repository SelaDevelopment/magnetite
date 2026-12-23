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
    void onlyUnusedTemporaryWorldsGo(@TempDir Path level) throws IOException {
        Path namespace = level.resolve("dimensions/magnetite");
        Path left = world(namespace, "temporary-1");
        Path open = world(namespace, "temporary-2");
        Path other = world(namespace, "arena");
        TemporaryFiles.sweep(namespace, "temporary-2"::equals);
        assertFalse(Files.exists(left));
        assertTrue(Files.exists(open.resolve("region/r.0.0.mca")));
        assertTrue(Files.exists(other.resolve("region/r.0.0.mca")));
    }

    @Test
    void otherFoldersStay(@TempDir Path level) throws IOException {
        Path elsewhere = level.resolve("plugins/magnetite");
        Path kept = world(elsewhere, "temporary-1");
        TemporaryFiles.sweep(elsewhere, name -> false);
        assertTrue(Files.exists(kept));
    }
}
