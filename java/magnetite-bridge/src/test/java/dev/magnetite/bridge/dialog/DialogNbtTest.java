package dev.magnetite.bridge.dialog;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import dev.magnetite.bridge.nbt.JsonNbt;
import io.papermc.paper.dialog.Dialog;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.data.dialog.ActionButton;
import io.papermc.paper.registry.data.dialog.DialogBase;
import io.papermc.paper.registry.data.dialog.action.DialogAction;
import io.papermc.paper.registry.data.dialog.body.DialogBody;
import io.papermc.paper.registry.data.dialog.input.DialogInput;
import io.papermc.paper.registry.data.dialog.input.SingleOptionDialogInput.OptionEntry;
import io.papermc.paper.registry.data.dialog.input.TextDialogInput.MultilineOptions;
import io.papermc.paper.registry.data.dialog.type.DialogType;
import io.papermc.paper.registry.set.RegistrySet;
import java.util.List;
import java.util.Map;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.ClickEvent;
import org.junit.jupiter.api.Test;

/** Checks the form dialogs built with the Paper API are sent in. */
class DialogNbtTest {

    private static Map<?, ?> write(DialogBase base, DialogType type) {
        return (Map<?, ?>) DialogNbt.of(Dialog.create(factory -> factory.empty().base(base).type(type)));
    }

    private static DialogBase title() {
        return DialogBase.builder(Component.text("Title")).build();
    }

    @Test
    void theBaseWritesItsDefaults() {
        Map<?, ?> out = write(title(), DialogType.notice());
        assertEquals("minecraft:notice", out.get("type"));
        assertEquals("Title", out.get("title"));
        assertFalse(out.containsKey("external_title"));
        assertEquals(true, out.get("can_close_with_escape"));
        assertEquals(true, out.get("pause"));
        assertEquals("close", out.get("after_action"));
        assertEquals(List.of(), out.get("body"));
        assertEquals(List.of(), out.get("inputs"));
        assertEquals(Map.of("label", Map.of("translate", "gui.ok"), "width", 150), out.get("action"));
    }

    @Test
    void buttonsWriteTheirActions() {
        ActionButton open = ActionButton.builder(Component.text("Open")).width(80)
                .action(DialogAction.staticAction(ClickEvent.openUrl("https://example.org"))).build();
        ActionButton run = ActionButton.builder(Component.text("Run")).tooltip(Component.text("Hint"))
                .action(DialogAction.commandTemplate("say $(word)")).build();
        ActionButton custom = ActionButton.builder(Component.text("Custom"))
                .action(DialogAction.customClick(Key.key("a:b"), null)).build();
        Map<?, ?> out = write(title(), DialogType.multiAction(List.of(open, run, custom)).columns(3).build());
        assertEquals("minecraft:multi_action", out.get("type"));
        assertEquals(3, out.get("columns"));
        assertFalse(out.containsKey("exit_action"));
        assertEquals(List.of(
                Map.of("label", "Open", "width", 80,
                        "action", Map.of("type", "open_url", "url", "https://example.org")),
                Map.of("label", "Run", "tooltip", "Hint", "width", 150,
                        "action", Map.of("type", "minecraft:dynamic/run_command", "template", "say $(word)")),
                Map.of("label", "Custom", "width", 150,
                        "action", Map.of("type", "minecraft:dynamic/custom", "id", "a:b"))),
                out.get("actions"));
    }

    @Test
    void bodiesAndInputsKeepEveryField() {
        DialogBase base = DialogBase.builder(Component.text("Form"))
                .externalTitle(Component.text("Short"))
                .canCloseWithEscape(false)
                .pause(false)
                .afterAction(DialogBase.DialogAfterAction.WAIT_FOR_RESPONSE)
                .body(List.of(DialogBody.plainMessage(Component.text("Hello"), 120)))
                .inputs(List.of(
                        DialogInput.bool("agree", Component.text("Agree")).initial(true).build(),
                        DialogInput.numberRange("size", Component.text("Size"), 1, 5).step(0.5f).build(),
                        DialogInput.singleOption("pick", Component.text("Pick"),
                                List.of(OptionEntry.create("one", null, true))).build(),
                        DialogInput.text("note", Component.text("Note")).maxLength(64)
                                .multiline(MultilineOptions.create(4, null)).build()))
                .build();
        Map<?, ?> out = write(base, DialogType.confirmation(
                ActionButton.builder(Component.text("Yes")).build(),
                ActionButton.builder(Component.text("No")).build()));
        assertEquals("Short", out.get("external_title"));
        assertEquals(false, out.get("can_close_with_escape"));
        assertEquals("wait_for_response", out.get("after_action"));
        assertEquals(List.of(Map.of("type", "minecraft:plain_message", "contents", "Hello", "width", 120)),
                out.get("body"));
        assertEquals(List.of(
                Map.of("key", "agree", "type", "minecraft:boolean", "label", "Agree", "initial", true,
                        "on_true", "true", "on_false", "false"),
                Map.of("key", "size", "type", "minecraft:number_range", "width", 200, "label", "Size",
                        "label_format", "options.generic_value", "start", 1f, "end", 5f, "step", 0.5f),
                Map.of("key", "pick", "type", "minecraft:single_option", "width", 200,
                        "options", List.of(Map.of("id", "one", "initial", true)), "label", "Pick",
                        "label_visible", true),
                Map.of("key", "note", "type", "minecraft:text", "width", 200, "label", "Note",
                        "label_visible", true, "initial", "", "max_length", 64,
                        "multiline", Map.of("max_lines", 4))),
                out.get("inputs"));
        assertEquals(Map.of("label", "Yes", "width", 150), out.get("yes"));
        assertEquals(Map.of("label", "No", "width", 150), out.get("no"));
    }

    @Test
    void valuesTheClientRefusesAreRefusedHere() {
        assertThrows(IllegalArgumentException.class, () -> ActionButton.builder(Component.text("a")).width(0));
        assertThrows(IllegalArgumentException.class,
                () -> DialogInput.text("not a name", Component.text("a")).build());
        assertThrows(IllegalArgumentException.class, () -> DialogType.multiAction(List.of()).build());
        assertThrows(IllegalArgumentException.class, () -> DialogBase.builder(Component.text("a"))
                .afterAction(DialogBase.DialogAfterAction.NONE).build());
    }

    private static void survives(DialogBase base, DialogType type) {
        Object written = DialogNbt.of(Dialog.create(factory -> factory.empty().base(base).type(type)));
        assertEquals(written, DialogNbt.of(DialogReader.read(written)));
        JsonObject file = JsonNbt.back(written).getAsJsonObject();
        assertEquals(JsonNbt.back(written), JsonNbt.back(DialogNbt.of(DialogReader.read(file))));
    }

    @Test
    @SuppressWarnings("removal")
    void readingGivesBackWhatWasWritten() {
        ActionButton open = ActionButton.builder(Component.text("Open")).tooltip(Component.text("Hint"))
                .action(DialogAction.staticAction(ClickEvent.openUrl("https://example.org"))).build();
        ActionButton run = ActionButton.builder(Component.text("Run")).width(80)
                .action(DialogAction.commandTemplate("say $(word)")).build();
        ActionButton custom = ActionButton.builder(Component.text("Custom"))
                .action(DialogAction.customClick(Key.key("a:b"), null)).build();
        DialogBase form = DialogBase.builder(Component.text("Form")).externalTitle(Component.text("Short"))
                .canCloseWithEscape(false).afterAction(DialogBase.DialogAfterAction.WAIT_FOR_RESPONSE)
                .body(List.of(DialogBody.plainMessage(Component.text("Hello"), 120)))
                .inputs(List.of(DialogInput.bool("agree", Component.text("Agree")).initial(true).build(),
                        DialogInput.numberRange("size", Component.text("Size"), 1, 5).step(0.5f).build(),
                        DialogInput.singleOption("pick", Component.text("Pick"),
                                List.of(OptionEntry.create("one", Component.text("One"), true))).build(),
                        DialogInput.text("note", Component.text("Note")).maxLength(64)
                                .multiline(MultilineOptions.create(4, null)).build()))
                .build();
        survives(form, DialogType.multiAction(List.of(open, run, custom)).columns(3).exitAction(run).build());
        survives(title(), DialogType.confirmation(open, custom));
        survives(title(), DialogType.notice());
        survives(title(), DialogType.serverLinks(null, 1, 310));
        Dialog inner = Dialog.create(factory -> factory.empty().base(title()).type(DialogType.notice()));
        survives(title(), DialogType.dialogList(RegistrySet.valueSet(RegistryKey.DIALOG, List.of(inner))).build());
        survives(title(), DialogType.dialogList(RegistrySet.keySet(RegistryKey.DIALOG,
                TypedKey.create(RegistryKey.DIALOG, "shop:menu"))).build());
    }

    @Test
    void shortFormsOfDataFilesAreRead() {
        InlineDialog read = DialogReader.read(JsonParser.parseString("""
                {"type":"dialog_list","title":"Menus","dialogs":"#shop:menus","body":{"type":"plain_message",
                "contents":{"text":"Pick"}},"exit_action":{"label":"Back"}}""").getAsJsonObject());
        Map<?, ?> out = (Map<?, ?>) DialogNbt.of(read);
        assertEquals("minecraft:dialog_list", out.get("type"));
        assertEquals("#shop:menus", out.get("dialogs"));
        assertEquals(2, out.get("columns"));
        assertEquals(150, out.get("button_width"));
        assertEquals(List.of(Map.of("type", "minecraft:plain_message", "contents", "Pick", "width", 200)),
                out.get("body"));
        assertEquals(Map.of("label", "Back", "width", 150), out.get("exit_action"));
        assertEquals(true, out.get("pause"));
    }
}
