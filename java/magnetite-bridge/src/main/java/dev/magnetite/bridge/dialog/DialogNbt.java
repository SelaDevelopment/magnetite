package dev.magnetite.bridge.dialog;

import dev.magnetite.bridge.inventory.TextNbt;
import dev.magnetite.bridge.nbt.Nbt;
import io.papermc.paper.dialog.Dialog;
import io.papermc.paper.registry.data.dialog.ActionButton;
import io.papermc.paper.registry.data.dialog.DialogBase;
import io.papermc.paper.registry.data.dialog.DialogRegistryEntry;
import io.papermc.paper.registry.data.dialog.action.DialogAction;
import io.papermc.paper.registry.data.dialog.body.DialogBody;
import io.papermc.paper.registry.data.dialog.body.ItemDialogBody;
import io.papermc.paper.registry.data.dialog.body.PlainMessageDialogBody;
import io.papermc.paper.registry.data.dialog.input.BooleanDialogInput;
import io.papermc.paper.registry.data.dialog.input.DialogInput;
import io.papermc.paper.registry.data.dialog.input.NumberRangeDialogInput;
import io.papermc.paper.registry.data.dialog.input.SingleOptionDialogInput;
import io.papermc.paper.registry.data.dialog.input.TextDialogInput;
import io.papermc.paper.registry.data.dialog.type.ConfirmationType;
import io.papermc.paper.registry.data.dialog.type.DialogListType;
import io.papermc.paper.registry.data.dialog.type.MultiActionType;
import io.papermc.paper.registry.data.dialog.type.NoticeType;
import io.papermc.paper.registry.data.dialog.type.ServerLinksType;
import io.papermc.paper.registry.holder.RegistryHolder;
import io.papermc.paper.registry.set.RegistryHolderSet;
import io.papermc.paper.registry.set.RegistryKeySet;
import io.papermc.paper.registry.set.RegistrySet;
import io.papermc.paper.registry.set.RegistryValueSet;
import io.papermc.paper.registry.tag.Tag;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import net.kyori.adventure.nbt.api.BinaryTagHolder;
import net.kyori.adventure.text.Component;
import org.jspecify.annotations.Nullable;

/** Writes dialogs in the form data packs and the client use. */
@SuppressWarnings("removal")
public final class DialogNbt {

    private DialogNbt() {
    }

    /** A registered dialog as its key, an inline one as a compound. */
    public static Object of(Dialog dialog) {
        return dialog instanceof DialogRegistryEntry entry ? compound(entry) : dialog.getKey().toString();
    }

    private static Map<String, Object> compound(DialogRegistryEntry entry) {
        Map<String, Object> out = Nbt.compound();
        switch (entry.type()) {
            case ConfirmationType t -> {
                out.put("type", "minecraft:confirmation");
                out.put("yes", button(t.yesButton()));
                out.put("no", button(t.noButton()));
            }
            case DialogListType t -> {
                out.put("type", "minecraft:dialog_list");
                out.put("dialogs", set(t.dialogs()));
                exit(out, t.exitAction());
                out.put("columns", t.columns());
                out.put("button_width", t.buttonWidth());
            }
            case MultiActionType t -> {
                out.put("type", "minecraft:multi_action");
                out.put("actions", t.actions().stream().map(DialogNbt::button).toList());
                exit(out, t.exitAction());
                out.put("columns", t.columns());
            }
            case NoticeType t -> {
                out.put("type", "minecraft:notice");
                out.put("action", button(t.action()));
            }
            case ServerLinksType t -> {
                out.put("type", "minecraft:server_links");
                exit(out, t.exitAction());
                out.put("columns", t.columns());
                out.put("button_width", t.buttonWidth());
            }
        }
        base(out, entry.base());
        return out;
    }

    private static void base(Map<String, Object> out, DialogBase base) {
        out.put("title", TextNbt.of(base.title()));
        text(out, "external_title", base.externalTitle());
        out.put("can_close_with_escape", base.canCloseWithEscape());
        out.put("pause", base.pause());
        out.put("after_action", DialogBase.DialogAfterAction.NAMES.keyOrThrow(base.afterAction()));
        out.put("body", base.body().stream().map(DialogNbt::body).toList());
        out.put("inputs", base.inputs().stream().map(DialogNbt::input).toList());
    }

    // Names, a tag, or dialogs written in place.
    private static Object set(RegistrySet<Dialog> dialogs) {
        if (dialogs instanceof Tag<?> tag) {
            return "#" + tag.tagKey().key().asString();
        }
        List<Object> out = new ArrayList<>();
        if (dialogs instanceof RegistryKeySet<Dialog> keys) {
            keys.values().forEach(key -> out.add(key.key().asString()));
        } else if (dialogs instanceof RegistryValueSet<Dialog> values) {
            values.values().forEach(value -> out.add(of(value)));
        } else if (dialogs instanceof RegistryHolderSet<?, ?> holders) {
            holders.holders().forEach(holder -> out.add(holder instanceof RegistryHolder.Reference<?, ?> r
                    ? r.key().key().asString() : of((Dialog) holder.value())));
        }
        return out;
    }

    private static void exit(Map<String, Object> out, @Nullable ActionButton button) {
        if (button != null) {
            out.put("exit_action", button(button));
        }
    }

    private static void text(Map<String, Object> out, String key, @Nullable Component text) {
        if (text != null) {
            out.put(key, TextNbt.of(text));
        }
    }

    private static Map<String, Object> button(ActionButton button) {
        Map<String, Object> out = Nbt.compound();
        out.put("label", TextNbt.of(button.label()));
        text(out, "tooltip", button.tooltip());
        out.put("width", button.width());
        DialogAction action = button.action();
        if (action != null) {
            out.put("action", action(action));
        }
        return out;
    }

    private static Map<String, Object> action(DialogAction action) {
        Map<String, Object> out = Nbt.compound();
        switch (action) {
            case DialogAction.CommandTemplateAction a -> {
                out.put("type", "minecraft:dynamic/run_command");
                out.put("template", a.template());
            }
            case DialogAction.CustomClickAction a -> {
                out.put("type", "minecraft:dynamic/custom");
                out.put("id", a.id().asString());
                BinaryTagHolder additions = a.additions();
                if (additions != null) {
                    out.put("additions", TextNbt.parse(additions.string()));
                }
            }
            // A click event with its action as the type.
            case DialogAction.StaticAction a -> TextNbt.clickEvent(a.value())
                    .forEach((key, value) -> out.put(key.equals("action") ? "type" : key, value));
        }
        return out;
    }

    private static Map<String, Object> message(PlainMessageDialogBody body) {
        Map<String, Object> out = Nbt.compound();
        out.put("contents", TextNbt.of(body.contents()));
        out.put("width", body.width());
        return out;
    }

    private static Map<String, Object> body(DialogBody body) {
        return switch (body) {
            case PlainMessageDialogBody b -> {
                Map<String, Object> out = message(b);
                out.put("type", "minecraft:plain_message");
                yield out;
            }
            case ItemDialogBody b -> {
                Map<String, Object> out = Nbt.compound();
                out.put("type", "minecraft:item");
                out.put("item", TextNbt.item(b.item()));
                PlainMessageDialogBody description = b.description();
                if (description != null) {
                    out.put("description", message(description));
                }
                out.put("show_decorations", b.showDecorations());
                out.put("show_tooltip", b.showTooltip());
                out.put("width", b.width());
                out.put("height", b.height());
                yield out;
            }
        };
    }

    private static Map<String, Object> input(DialogInput input) {
        Map<String, Object> out = Nbt.compound();
        out.put("key", input.key());
        switch (input) {
            case BooleanDialogInput i -> {
                out.put("type", "minecraft:boolean");
                out.put("label", TextNbt.of(i.label()));
                out.put("initial", i.initial());
                out.put("on_true", i.onTrue());
                out.put("on_false", i.onFalse());
            }
            case NumberRangeDialogInput i -> {
                out.put("type", "minecraft:number_range");
                out.put("width", i.width());
                out.put("label", TextNbt.of(i.label()));
                out.put("label_format", i.labelFormat());
                out.put("start", i.start());
                out.put("end", i.end());
                some(out, "initial", i.initial());
                some(out, "step", i.step());
            }
            case SingleOptionDialogInput i -> {
                out.put("type", "minecraft:single_option");
                out.put("width", i.width());
                out.put("options", i.entries().stream().map(DialogNbt::option).toList());
                out.put("label", TextNbt.of(i.label()));
                out.put("label_visible", i.labelVisible());
            }
            case TextDialogInput i -> {
                out.put("type", "minecraft:text");
                out.put("width", i.width());
                out.put("label", TextNbt.of(i.label()));
                out.put("label_visible", i.labelVisible());
                out.put("initial", i.initial());
                out.put("max_length", i.maxLength());
                TextDialogInput.MultilineOptions lines = i.multiline();
                if (lines != null) {
                    Map<String, Object> m = Nbt.compound();
                    some(m, "max_lines", lines.maxLines());
                    some(m, "height", lines.height());
                    out.put("multiline", m);
                }
            }
        }
        return out;
    }

    private static Map<String, Object> option(SingleOptionDialogInput.OptionEntry entry) {
        Map<String, Object> out = Nbt.compound();
        out.put("id", entry.id());
        text(out, "display", entry.display());
        out.put("initial", entry.initial());
        return out;
    }

    private static void some(Map<String, Object> out, String key, @Nullable Object value) {
        if (value != null) {
            out.put(key, value);
        }
    }
}
