package dev.magnetite.bridge.server;

import java.util.function.Consumer;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;

/** Gives every plain serializer English texts. */
@SuppressWarnings("UnstableApiUsage")
public final class PlainTextProvider implements PlainTextComponentSerializer.Provider {

    /** Creates the service. Called by the service loader. */
    public PlainTextProvider() {
    }

    @Override
    public PlainTextComponentSerializer plainTextSimple() {
        return PlainTextComponentSerializer.builder().flattener(Translations.FLATTENER).build();
    }

    @Override
    public Consumer<PlainTextComponentSerializer.Builder> plainText() {
        return builder -> builder.flattener(Translations.FLATTENER);
    }
}
