package dev.magnetite.bridge.dialog;

import com.google.gson.JsonObject;
import dev.magnetite.bridge.bootstrap.EventTag;
import dev.magnetite.bridge.inventory.TextNbt;
import dev.magnetite.bridge.nbt.JsonNbt;
import dev.magnetite.bridge.nbt.Snbt;
import dev.magnetite.bridge.registry.RegistryHolders;
import io.papermc.paper.dialog.Dialog;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.data.dialog.ActionButton;
import io.papermc.paper.registry.data.dialog.DialogBase;
import io.papermc.paper.registry.data.dialog.DialogRegistryEntry;
import io.papermc.paper.registry.data.dialog.action.DialogAction;
import io.papermc.paper.registry.data.dialog.body.DialogBody;
import io.papermc.paper.registry.data.dialog.body.PlainMessageDialogBody;
import io.papermc.paper.registry.data.dialog.input.DialogInput;
import io.papermc.paper.registry.data.dialog.input.SingleOptionDialogInput.OptionEntry;
import io.papermc.paper.registry.data.dialog.input.TextDialogInput.MultilineOptions;
import io.papermc.paper.registry.data.dialog.type.DialogType;
import io.papermc.paper.registry.set.RegistryHolderSetBuilder;
import io.papermc.paper.registry.set.RegistrySet;
import io.papermc.paper.registry.tag.TagKey;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Function;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.nbt.api.BinaryTagHolder;
import net.kyori.adventure.text.Component;
import org.jspecify.annotations.Nullable;

/** Reads dialogs in the form data packs and the client use. */
@SuppressWarnings("removal")
public final class DialogReader {

    private static final String WIDTH = "width";
    private static final String INITIAL = "initial";
    private static final String LABEL_VISIBLE = "label_visible";
    private static final int WIDE = 200;
    private static final int NARROW = 150;

    private final Map<?, ?> fields;

    private DialogReader(Object fields) {
        if (!(fields instanceof Map<?, ?> map)) {
            throw new IllegalArgumentException("Not a part of a dialog, " + fields);
        }
        this.fields = map;
    }

    /** Reads the data file of a dialog. */
    public static InlineDialog read(JsonObject data) {
        return read(JsonNbt.of(data));
    }

    /** Reads a dialog from its NBT form. */
    static InlineDialog read(Object nbt) {
        DialogReader in = new DialogReader(nbt);
        return new InlineDialog(in.base(), in.dialogType());
    }

    private Object need(String key) {
        Object value = fields.get(key);
        if (value == null) {
            throw new IllegalArgumentException("A dialog part has no " + key);
        }
        return value;
    }

    private <T> @Nullable T may(String key, Function<Object, T> read) {
        Object value = fields.get(key);
        return value == null ? null : read.apply(value);
    }

    private String text(String key, String fallback) {
        return fields.get(key) instanceof String value ? value : fallback;
    }

    private int whole(String key, int fallback) {
        return fields.get(key) instanceof Number value ? value.intValue() : fallback;
    }

    private @Nullable Float number(String key) {
        return fields.get(key) instanceof Number value ? value.floatValue() : null;
    }

    private @Nullable Integer count(String key) {
        return fields.get(key) instanceof Number value ? value.intValue() : null;
    }

    private boolean flag(String key, boolean fallback) {
        return switch (fields.get(key)) {
            case Boolean value -> value;
            case Number value -> value.intValue() != 0;
            case null, default -> fallback;
        };
    }

    private Component label() {
        return TextNbt.read(need("label"));
    }

    private String type() {
        return Key.key(String.valueOf(need("type"))).value();
    }

    private static <T> List<T> all(@Nullable Object value, Function<Object, T> read) {
        return value instanceof List<?> list ? list.stream().map(item -> read.apply((Object) item)).toList()
                : value == null ? List.of() : List.of(read.apply(value));
    }

    private DialogBase base() {
        return DialogBase.create(TextNbt.read(need("title")), may("external_title", TextNbt::read),
                flag("can_close_with_escape", true), flag("pause", true),
                DialogBase.DialogAfterAction.NAMES.valueOrThrow(text("after_action", "close")),
                all(fields.get("body"), DialogReader::body), all(fields.get("inputs"), DialogReader::input));
    }

    private DialogType dialogType() {
        ActionButton exit = may("exit_action", DialogReader::button);
        return switch (type()) {
            case "confirmation" -> DialogType.confirmation(button(need("yes")), button(need("no")));
            case "dialog_list" -> DialogType.dialogList(dialogs(need("dialogs")), exit, whole("columns", 2),
                    whole("button_width", NARROW));
            case "multi_action" -> DialogType.multiAction(all(need("actions"), DialogReader::button), exit,
                    whole("columns", 2));
            case "server_links" -> DialogType.serverLinks(exit, whole("columns", 2), whole("button_width", NARROW));
            case "notice" -> {
                ActionButton action = may("action", DialogReader::button);
                yield action == null ? DialogType.notice() : DialogType.notice(action);
            }
            default -> throw new IllegalArgumentException("Unknown dialog type " + type());
        };
    }

    // Names, a tag, or dialogs written in place.
    private static RegistrySet<Dialog> dialogs(Object value) {
        if (value instanceof String tag && tag.startsWith("#")) {
            return new EventTag<>(TagKey.create(RegistryKey.DIALOG, Key.key(tag.substring(1))));
        }
        List<Object> listed = all(value, Function.identity());
        if (listed.stream().allMatch(String.class::isInstance)) {
            return RegistrySet.keySet(RegistryKey.DIALOG, listed.stream().map(DialogReader::name).toList());
        }
        RegistryHolderSetBuilder<Dialog, DialogRegistryEntry, DialogRegistryEntry.Builder> out =
                new RegistryHolders().registryHolderSetBuilder(RegistryKey.DIALOG);
        for (Object dialog : listed) {
            if (dialog instanceof String) {
                out.add(name(dialog));
            } else {
                out.add(read(dialog));
            }
        }
        return out.build();
    }

    private static TypedKey<Dialog> name(Object value) {
        return TypedKey.create(RegistryKey.DIALOG, Key.key((String) value));
    }

    private static ActionButton button(Object value) {
        DialogReader in = new DialogReader(value);
        return ActionButton.create(in.label(), in.may("tooltip", TextNbt::read), in.whole(WIDTH, NARROW),
                in.may("action", DialogReader::action));
    }

    private static DialogAction action(Object value) {
        DialogReader in = new DialogReader(value);
        return switch (in.type()) {
            case "dynamic/run_command" -> DialogAction.commandTemplate(String.valueOf(in.need("template")));
            case "dynamic/custom" -> DialogAction.customClick(Key.key(String.valueOf(in.need("id"))),
                    in.may("additions", nbt -> BinaryTagHolder.binaryTagHolder(Snbt.compact(nbt))));
            // A click event with its action as the type.
            default -> {
                Map<String, Object> click = new HashMap<>();
                in.fields.forEach((key, field) -> click.put(String.valueOf(key), field));
                click.remove("type");
                click.put("action", in.type());
                yield DialogAction.staticAction(TextNbt.readClickEvent(click));
            }
        };
    }

    private static DialogBody body(Object value) {
        DialogReader in = new DialogReader(value);
        return switch (in.type()) {
            case "plain_message" -> message(value);
            case "item" -> DialogBody.item(TextNbt.readItem(in.need("item")),
                    in.may("description", DialogReader::message), in.flag("show_decorations", true),
                    in.flag("show_tooltip", true), in.whole(WIDTH, 16), in.whole("height", 16));
            default -> throw new IllegalArgumentException("Unknown dialog body " + in.type());
        };
    }

    // A message or only its text.
    private static PlainMessageDialogBody message(Object value) {
        if (value instanceof Map<?, ?> map && map.containsKey("contents")) {
            return DialogBody.plainMessage(TextNbt.read(map.get("contents")), new DialogReader(map).whole(WIDTH, WIDE));
        }
        return DialogBody.plainMessage(TextNbt.read(value), WIDE);
    }

    private static DialogInput input(Object value) {
        DialogReader in = new DialogReader(value);
        String key = String.valueOf(in.need("key"));
        Component label = in.label();
        return switch (in.type()) {
            case "boolean" -> DialogInput.bool(key, label, in.flag(INITIAL, false), in.text("on_true", "true"),
                    in.text("on_false", "false"));
            case "number_range" -> DialogInput.numberRange(key, in.whole(WIDTH, WIDE), label,
                    in.text("label_format", "options.generic_value"), ((Number) in.need("start")).floatValue(),
                    ((Number) in.need("end")).floatValue(), in.number(INITIAL), in.number("step"));
            case "single_option" -> DialogInput.singleOption(key, in.whole(WIDTH, WIDE),
                    all(in.need("options"), DialogReader::option), label, in.flag(LABEL_VISIBLE, true));
            case "text" -> DialogInput.text(key, in.whole(WIDTH, WIDE), label, in.flag(LABEL_VISIBLE, true),
                    in.text(INITIAL, ""), in.whole("max_length", 32), in.may("multiline", DialogReader::lines));
            default -> throw new IllegalArgumentException("Unknown dialog input " + in.type());
        };
    }

    // An option or only its id.
    private static OptionEntry option(Object value) {
        if (value instanceof String id) {
            return OptionEntry.create(id, null, false);
        }
        DialogReader in = new DialogReader(value);
        return OptionEntry.create(String.valueOf(in.need("id")), in.may("display", TextNbt::read),
                in.flag(INITIAL, false));
    }

    private static MultilineOptions lines(Object value) {
        DialogReader in = new DialogReader(value);
        return MultilineOptions.create(in.count("max_lines"), in.count("height"));
    }
}
