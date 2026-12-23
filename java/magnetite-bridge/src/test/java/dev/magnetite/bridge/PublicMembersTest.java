package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.bridge.server.MagnetiteServer;
import java.io.IOException;
import java.net.URISyntaxException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.stream.Stream;
import org.bukkit.craftbukkit.CraftServer;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.craftbukkit.inventory.CraftInventory;
import org.bukkit.craftbukkit.inventory.CraftInventoryView;
import org.junit.jupiter.api.Test;

/** Reads the members of the classes behind Bukkit objects on a server without Mojang's jar. */
class PublicMembersTest {

    private static final Path BRIDGE = Path.of("dev/magnetite/bridge");

    private static void read(Class<?> type, List<String> failed) {
        try {
            type.getMethods();
            type.getDeclaredMethods();
            type.getDeclaredFields();
            type.getDeclaredConstructors();
        } catch (LinkageError e) {
            failed.add(type.getName() + " needs " + e.getMessage());
        }
    }

    @Test
    void pluginsCanListTheMembersOfEveryClass() throws IOException, URISyntaxException, ClassNotFoundException {
        Path root = Path.of(MagnetiteServer.class.getProtectionDomain().getCodeSource().getLocation().toURI());
        List<Path> files;
        try (Stream<Path> walk = Files.walk(root.resolve(BRIDGE))) {
            files = walk.map(root::relativize)
                    .filter(file -> file.toString().endsWith(".class") && !file.startsWith(BRIDGE.resolve("vanilla")))
                    .toList();
        }
        assertTrue(files.size() > 100);
        List<String> failed = new ArrayList<>();
        for (Path file : files) {
            String name = file.toString().replace(file.getFileSystem().getSeparator(), ".");
            read(Class.forName(name.substring(0, name.length() - ".class".length()), false,
                    PublicMembersTest.class.getClassLoader()), failed);
        }
        for (Class<?> type : List.of(CraftServer.class, CraftWorld.class, CraftPlayer.class, CraftInventory.class,
                CraftInventoryView.class)) {
            read(type, failed);
        }
        assertEquals(List.of(), failed);
    }
}
