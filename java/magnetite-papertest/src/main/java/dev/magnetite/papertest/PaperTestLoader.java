package dev.magnetite.papertest;

import io.papermc.paper.plugin.loader.PluginClasspathBuilder;
import io.papermc.paper.plugin.loader.PluginLoader;
import io.papermc.paper.plugin.loader.library.impl.JarLibrary;
import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;

/** Unpacks the bundled library jar into the data folder and puts it on the class path. */
public final class PaperTestLoader implements PluginLoader {

    /** Creates the loader. The server calls this. */
    public PaperTestLoader() {
    }

    @Override
    public void classloader(PluginClasspathBuilder classpathBuilder) {
        Path target = classpathBuilder.getContext().getDataDirectory().resolve("lib").resolve("papertest-lib.jar");
        try (InputStream in = PaperTestLoader.class.getResourceAsStream("/lib/papertest-lib.jar")) {
            if (in == null) {
                throw new IOException("the library jar is missing from the plugin");
            }
            Files.createDirectories(target.getParent());
            Files.copy(in, target, StandardCopyOption.REPLACE_EXISTING);
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
        classpathBuilder.addLibrary(new JarLibrary(target));
    }
}
