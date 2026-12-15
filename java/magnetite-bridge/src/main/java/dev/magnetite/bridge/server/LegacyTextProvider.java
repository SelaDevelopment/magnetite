package dev.magnetite.bridge.server;

import java.util.function.Consumer;
import net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer;

/** Gives every legacy serializer hex colors and English texts. */
@SuppressWarnings("UnstableApiUsage")
public final class LegacyTextProvider implements LegacyComponentSerializer.Provider {

    /** Creates the service. Called by the service loader. */
    public LegacyTextProvider() {
    }

    private static LegacyComponentSerializer with(char character) {
        return LegacyComponentSerializer.builder().flattener(Translations.FLATTENER).character(character).hexColors()
                .useUnusualXRepeatedCharacterHexFormat().build();
    }

    @Override
    public LegacyComponentSerializer legacyAmpersand() {
        return with(LegacyComponentSerializer.AMPERSAND_CHAR);
    }

    @Override
    public LegacyComponentSerializer legacySection() {
        return with(LegacyComponentSerializer.SECTION_CHAR);
    }

    @Override
    public Consumer<LegacyComponentSerializer.Builder> legacy() {
        return builder -> builder.flattener(Translations.FLATTENER);
    }
}
