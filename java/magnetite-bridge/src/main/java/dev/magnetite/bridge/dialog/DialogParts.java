package dev.magnetite.bridge.dialog;

import com.google.common.base.Preconditions;
import io.papermc.paper.dialog.Dialog;
import io.papermc.paper.registry.data.dialog.ActionButton;
import io.papermc.paper.registry.data.dialog.DialogBase;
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
import io.papermc.paper.registry.set.RegistrySet;
import java.util.List;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.nbt.api.BinaryTagHolder;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.ClickEvent;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The values a dialog is made of, each checked against what the client accepts. */
final class DialogParts {

    private static final int MAX_WIDTH = 1024;
    private static final int MAX_ITEM_SIZE = 256;
    private static final int MAX_TEXT_HEIGHT = 512;

    private DialogParts() {
    }

    static int checkWidth(int width) {
        Preconditions.checkArgument(width >= 1 && width <= MAX_WIDTH, "Width must be between 1 and 1024, got %s",
                width);
        return width;
    }

    static int checkColumns(int columns) {
        Preconditions.checkArgument(columns > 0, "Columns must be positive, got %s", columns);
        return columns;
    }

    // Input names become variables of command templates.
    private static void checkName(String key) {
        Preconditions.checkArgument(key.chars().allMatch(c -> Character.isLetterOrDigit(c) || c == '_'),
                "%s is not a valid input name", key);
    }

    record Base(Component title, @Nullable Component externalTitle, boolean canCloseWithEscape, boolean pause,
            DialogAfterAction afterAction, List<DialogBody> body, List<DialogInput> inputs) implements DialogBase {

        Base {
            Preconditions.checkArgument(!pause || afterAction != DialogAfterAction.NONE,
                    "A dialog that pauses the game must unpause it after an action");
            body = List.copyOf(body);
            inputs = List.copyOf(inputs);
        }
    }

    record Button(Component label, @Nullable Component tooltip, int width, @Nullable DialogAction action)
            implements ActionButton {

        Button {
            checkWidth(width);
        }
    }

    record Static(ClickEvent<?> value) implements DialogAction.StaticAction {
    }

    record Template(String template) implements DialogAction.CommandTemplateAction {
    }

    record Custom(Key id, @Nullable BinaryTagHolder additions) implements DialogAction.CustomClickAction {
    }

    record Message(Component contents, int width) implements PlainMessageDialogBody {

        Message {
            checkWidth(width);
        }
    }

    record Item(ItemStack item, @Nullable PlainMessageDialogBody description, boolean showDecorations,
            boolean showTooltip, int width, int height) implements ItemDialogBody {

        Item {
            Preconditions.checkArgument(!item.isEmpty(), "Item stack cannot be empty");
            Preconditions.checkArgument(width >= 1 && width <= MAX_ITEM_SIZE,
                    "Width must be between 1 and 256, got %s", width);
            Preconditions.checkArgument(height >= 1 && height <= MAX_ITEM_SIZE,
                    "Height must be between 1 and 256, got %s", height);
            item = item.clone();
        }

        @Override
        public ItemStack item() {
            return item.clone();
        }
    }

    record Bool(String key, Component label, boolean initial, String onTrue, String onFalse)
            implements BooleanDialogInput {

        Bool {
            checkName(key);
        }
    }

    record Range(String key, int width, Component label, String labelFormat, float start, float end,
            @Nullable Float initial, @Nullable Float step) implements NumberRangeDialogInput {

        Range {
            checkName(key);
            checkWidth(width);
            Preconditions.checkArgument(
                    initial == null || initial >= Math.min(start, end) && initial <= Math.max(start, end),
                    "The initial value %s is out of range", initial);
            Preconditions.checkArgument(step == null || step > 0, "The step must be positive, got %s", step);
        }
    }

    record Choice(String id, @Nullable Component display, boolean initial)
            implements SingleOptionDialogInput.OptionEntry {
    }

    record Options(String key, int width, List<OptionEntry> entries, Component label, boolean labelVisible)
            implements SingleOptionDialogInput {

        Options {
            checkName(key);
            checkWidth(width);
            Preconditions.checkArgument(!entries.isEmpty(), "A choice needs at least one option");
            Preconditions.checkArgument(entries.stream().filter(OptionEntry::initial).count() <= 1,
                    "Only one option can be the initial one");
            entries = List.copyOf(entries);
        }
    }

    record Lines(@Nullable Integer maxLines, @Nullable Integer height) implements TextDialogInput.MultilineOptions {

        Lines {
            Preconditions.checkArgument(maxLines == null || maxLines > 0, "Lines must be positive, got %s", maxLines);
            Preconditions.checkArgument(height == null || height >= 1 && height <= MAX_TEXT_HEIGHT,
                    "Height must be between 1 and 512, got %s", height);
        }
    }

    record Text(String key, int width, Component label, boolean labelVisible, String initial, int maxLength,
            @Nullable MultilineOptions multiline) implements TextDialogInput {

        Text {
            checkName(key);
            checkWidth(width);
            Preconditions.checkArgument(maxLength > 0, "The length limit must be positive, got %s", maxLength);
            Preconditions.checkArgument(initial.length() <= maxLength, "The initial text is longer than %s",
                    maxLength);
        }
    }

    record Confirmation(ActionButton yesButton, ActionButton noButton) implements ConfirmationType {
    }

    record Listing(RegistrySet<Dialog> dialogs, @Nullable ActionButton exitAction, int columns, int buttonWidth)
            implements DialogListType {

        Listing {
            checkColumns(columns);
            checkWidth(buttonWidth);
        }
    }

    record Actions(List<ActionButton> actions, @Nullable ActionButton exitAction, int columns)
            implements MultiActionType {

        Actions {
            Preconditions.checkArgument(!actions.isEmpty(), "A dialog needs at least one action");
            checkColumns(columns);
            actions = List.copyOf(actions);
        }
    }

    record Notice(ActionButton action) implements NoticeType {
    }

    record Links(@Nullable ActionButton exitAction, int columns, int buttonWidth) implements ServerLinksType {

        Links {
            checkColumns(columns);
            checkWidth(buttonWidth);
        }
    }
}
