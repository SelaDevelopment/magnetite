package dev.magnetite.bridge.server;

import java.awt.image.BufferedImage;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.util.Base64;
import javax.imageio.ImageIO;
import org.bukkit.util.CachedServerIcon;
import org.jspecify.annotations.Nullable;

/** A server list icon. */
public record MagnetiteServerIcon(@Nullable String data) implements CachedServerIcon {

    /** The icon of a server without one. */
    public static final MagnetiteServerIcon NONE = new MagnetiteServerIcon(null);

    /** Encodes a 64 by 64 image. */
    public static MagnetiteServerIcon of(BufferedImage image) throws IOException {
        if (image.getWidth() != 64) {
            throw new IllegalArgumentException("Must be 64 pixels wide");
        }
        if (image.getHeight() != 64) {
            throw new IllegalArgumentException("Must be 64 pixels high");
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        ImageIO.write(image, "PNG", out);
        return new MagnetiteServerIcon("data:image/png;base64," + Base64.getEncoder().encodeToString(out.toByteArray()));
    }

    /** Reads an image file. */
    public static MagnetiteServerIcon load(File file) throws IOException {
        BufferedImage image = ImageIO.read(file);
        if (image == null) {
            throw new IOException("Not an image " + file);
        }
        return of(image);
    }

    @Override
    public @Nullable String getData() {
        return data;
    }
}
