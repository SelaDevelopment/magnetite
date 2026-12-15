package dev.magnetite.bridge.server;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Consumer;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TranslatableComponent;
import net.kyori.adventure.text.TranslationArgument;
import net.kyori.adventure.text.flattener.ComponentFlattener;
import net.kyori.adventure.translation.GlobalTranslator;
import org.jspecify.annotations.Nullable;

/** Turns translation keys into the English texts of the game. */
public final class Translations {

    private static final int TEXT = 18;
    private static final Pattern ARGUMENT = Pattern.compile("%(?:(\\d+)\\$)?([s%])");
    private static final Map<String, String> KNOWN = new ConcurrentHashMap<>();

    /** Flattens components with English texts. */
    public static final ComponentFlattener FLATTENER = ComponentFlattener.basic().toBuilder()
            .complexMapper(TranslatableComponent.class, Translations::flatten).build();

    private Translations() {
    }

    /** The English text of a key with its placeholders. */
    public static @Nullable String english(String key) {
        String known = KNOWN.get(key);
        if (known != null) {
            return known;
        }
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(TEXT).text(key).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return null;
        }
        String text = in.text();
        KNOWN.put(key, text);
        return text;
    }

    private static void flatten(TranslatableComponent component, Consumer<Component> out) {
        String text = english(component.key());
        if (text == null) {
            // Plugins may bring their own texts.
            Component own = GlobalTranslator.render(component, Locale.US);
            if (!(own instanceof TranslatableComponent same) || !same.key().equals(component.key())) {
                out.accept(own);
                return;
            }
            text = component.fallback() == null ? component.key() : component.fallback();
        }
        List<TranslationArgument> arguments = component.arguments();
        Matcher matcher = ARGUMENT.matcher(text);
        int from = 0;
        int next = 0;
        while (matcher.find()) {
            if (matcher.start() > from) {
                out.accept(Component.text(text.substring(from, matcher.start())));
            }
            from = matcher.end();
            if (matcher.group(2).equals("%")) {
                out.accept(Component.text("%"));
                continue;
            }
            int at = matcher.group(1) == null ? next++ : Integer.parseInt(matcher.group(1)) - 1;
            if (at >= 0 && at < arguments.size()) {
                out.accept(arguments.get(at).asComponent());
            }
        }
        if (from < text.length()) {
            out.accept(Component.text(text.substring(from)));
        }
    }
}
