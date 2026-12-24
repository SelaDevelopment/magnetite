package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;

import java.io.IOException;
import java.io.InputStream;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.stream.Stream;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class PatchedJarTest {

    @Test
    void theJarHoldsTheClassesAndNamesThem(@TempDir Path dir) throws IOException {
        Path file = dir.resolve("made/minecraft-1.jar");
        Map<String, byte[]> classes = Map.of("a/B", new byte[] {1, 2}, "a/C", new byte[] {3});
        Map<String, Set<OwnMethod>> guarded = Map.of("a/C", Set.of(OwnMethod.TICK, OwnMethod.HURT));
        PatchedJar.write(file, classes, guarded);
        try (Stream<Path> files = Files.list(file.getParent())) {
            assertEquals(List.of(file), files.toList());
        }
        try (URLClassLoader loader = new URLClassLoader(new URL[] {file.toUri().toURL()}, null)) {
            assertArrayEquals(new byte[] {1, 2}, bytes(loader, "a/B.class"));
            PatchedJar.Content content = PatchedJar.parse(
                    new String(bytes(loader, PatchedJar.list(file)), StandardCharsets.UTF_8));
            assertEquals(classes.keySet(), content.types());
            assertEquals(guarded, content.guarded());
        }
    }

    private static byte[] bytes(ClassLoader loader, String name) throws IOException {
        try (InputStream in = loader.getResourceAsStream(name)) {
            assertNotNull(in);
            return in.readAllBytes();
        }
    }
}
