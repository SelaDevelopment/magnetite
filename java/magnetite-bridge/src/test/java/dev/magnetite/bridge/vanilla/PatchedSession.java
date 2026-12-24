package dev.magnetite.bridge.vanilla;

import java.io.File;
import java.io.IOException;
import java.net.URISyntaxException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;
import org.junit.platform.launcher.LauncherSession;
import org.junit.platform.launcher.LauncherSessionListener;

/** Patches the Minecraft classes before the search for tests loads them. */
public final class PatchedSession implements LauncherSessionListener {

    @Override
    public void launcherSessionOpened(LauncherSession session) {
        if (Boolean.getBoolean("magnetite.vanilla")) {
            File jar = jar();
            VanillaRuntime.start(List.of(jar));
            jar.delete();
        }
    }

    // The entity classes of the tests are plugin classes to the server.
    private static File jar() {
        try {
            Path tests = Path.of(PatchedSession.class.getProtectionDomain().getCodeSource().getLocation().toURI())
                    .resolve(PatchedSession.class.getPackageName().replace('.', '/'));
            Path jar = Files.createTempFile("entities", ".jar");
            try (var out = new ZipOutputStream(Files.newOutputStream(jar));
                    var types = Files.newDirectoryStream(tests, "OwnEntitiesVanillaTest$Made$*.class")) {
                for (Path type : types) {
                    out.putNextEntry(new ZipEntry(type.getFileName().toString()));
                    Files.copy(type, out);
                }
            }
            return jar.toFile();
        } catch (IOException | URISyntaxException e) {
            throw new IllegalStateException(e);
        }
    }
}
