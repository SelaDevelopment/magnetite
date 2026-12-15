package dev.magnetite.bridge.dialog;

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
import io.papermc.paper.registry.data.dialog.input.SingleOptionDialogInput.OptionEntry;
import io.papermc.paper.registry.data.dialog.input.TextDialogInput;
import io.papermc.paper.registry.data.dialog.type.DialogListType;
import io.papermc.paper.registry.data.dialog.type.MultiActionType;
import io.papermc.paper.registry.set.RegistrySet;
import java.util.List;
import net.kyori.adventure.text.Component;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The builders of dialog parts, starting from the defaults of the client. */
final class DialogBuilders {

    static final int BUTTON_WIDTH = 150;
    static final int BODY_WIDTH = 200;
    static final int COLUMNS = 2;

    private DialogBuilders() {
    }

    static final class Base implements DialogBase.Builder {

        private final Component title;
        private @Nullable Component externalTitle;
        private boolean canCloseWithEscape = true;
        private boolean pause = true;
        private DialogBase.DialogAfterAction afterAction = DialogBase.DialogAfterAction.CLOSE;
        private List<DialogBody> body = List.of();
        private List<DialogInput> inputs = List.of();

        Base(Component title) {
            this.title = title;
        }

        @Override
        public Base externalTitle(@Nullable Component externalTitle) {
            this.externalTitle = externalTitle;
            return this;
        }

        @Override
        public Base canCloseWithEscape(boolean canCloseWithEscape) {
            this.canCloseWithEscape = canCloseWithEscape;
            return this;
        }

        @Override
        public Base pause(boolean pause) {
            this.pause = pause;
            return this;
        }

        @Override
        public Base afterAction(DialogBase.DialogAfterAction afterAction) {
            this.afterAction = afterAction;
            return this;
        }

        @Override
        public Base body(List<? extends DialogBody> body) {
            this.body = List.copyOf(body);
            return this;
        }

        @Override
        public Base inputs(List<? extends DialogInput> inputs) {
            this.inputs = List.copyOf(inputs);
            return this;
        }

        @Override
        public DialogBase build() {
            return new DialogParts.Base(title, externalTitle, canCloseWithEscape, pause, afterAction, body, inputs);
        }
    }

    static final class Button implements ActionButton.Builder {

        private final Component label;
        private @Nullable Component tooltip;
        private int width = BUTTON_WIDTH;
        private @Nullable DialogAction action;

        Button(Component label) {
            this.label = label;
        }

        @Override
        public Button tooltip(@Nullable Component tooltip) {
            this.tooltip = tooltip;
            return this;
        }

        @Override
        public Button width(int width) {
            this.width = DialogParts.checkWidth(width);
            return this;
        }

        @Override
        public Button action(@Nullable DialogAction action) {
            this.action = action;
            return this;
        }

        @Override
        public ActionButton build() {
            return new DialogParts.Button(label, tooltip, width, action);
        }
    }

    static final class Item implements ItemDialogBody.Builder {

        private final ItemStack item;
        private @Nullable PlainMessageDialogBody description;
        private boolean showDecorations = true;
        private boolean showTooltip = true;
        private int width = 16;
        private int height = 16;

        Item(ItemStack item) {
            this.item = item.clone();
        }

        @Override
        public Item description(@Nullable PlainMessageDialogBody description) {
            this.description = description;
            return this;
        }

        @Override
        public Item showDecorations(boolean showDecorations) {
            this.showDecorations = showDecorations;
            return this;
        }

        @Override
        public Item showTooltip(boolean showTooltip) {
            this.showTooltip = showTooltip;
            return this;
        }

        @Override
        public Item width(int width) {
            this.width = width;
            return this;
        }

        @Override
        public Item height(int height) {
            this.height = height;
            return this;
        }

        @Override
        public ItemDialogBody build() {
            return new DialogParts.Item(item, description, showDecorations, showTooltip, width, height);
        }
    }

    static final class Bool implements BooleanDialogInput.Builder {

        private final String key;
        private final Component label;
        private boolean initial;
        private String onTrue = "true";
        private String onFalse = "false";

        Bool(String key, Component label) {
            this.key = key;
            this.label = label;
        }

        @Override
        public Bool initial(boolean initial) {
            this.initial = initial;
            return this;
        }

        @Override
        public Bool onTrue(String onTrue) {
            this.onTrue = onTrue;
            return this;
        }

        @Override
        public Bool onFalse(String onFalse) {
            this.onFalse = onFalse;
            return this;
        }

        @Override
        public BooleanDialogInput build() {
            return new DialogParts.Bool(key, label, initial, onTrue, onFalse);
        }
    }

    static final class Range implements NumberRangeDialogInput.Builder {

        private final String key;
        private final Component label;
        private final float start;
        private final float end;
        private int width = BODY_WIDTH;
        private String labelFormat = "options.generic_value";
        private @Nullable Float initial;
        private @Nullable Float step;

        Range(String key, Component label, float start, float end) {
            this.key = key;
            this.label = label;
            this.start = start;
            this.end = end;
        }

        @Override
        public Range width(int width) {
            this.width = DialogParts.checkWidth(width);
            return this;
        }

        @Override
        public Range labelFormat(String labelFormat) {
            this.labelFormat = labelFormat;
            return this;
        }

        @Override
        public Range initial(@Nullable Float initial) {
            this.initial = initial;
            return this;
        }

        @Override
        public Range step(@Nullable Float step) {
            this.step = step;
            return this;
        }

        @Override
        public NumberRangeDialogInput build() {
            return new DialogParts.Range(key, width, label, labelFormat, start, end, initial, step);
        }
    }

    static final class Options implements SingleOptionDialogInput.Builder {

        private final String key;
        private final Component label;
        private final List<OptionEntry> entries;
        private int width = BODY_WIDTH;
        private boolean labelVisible = true;

        Options(String key, Component label, List<OptionEntry> entries) {
            this.key = key;
            this.label = label;
            this.entries = List.copyOf(entries);
        }

        @Override
        public Options width(int width) {
            this.width = DialogParts.checkWidth(width);
            return this;
        }

        @Override
        public Options labelVisible(boolean labelVisible) {
            this.labelVisible = labelVisible;
            return this;
        }

        @Override
        public SingleOptionDialogInput build() {
            return new DialogParts.Options(key, width, entries, label, labelVisible);
        }
    }

    static final class Text implements TextDialogInput.Builder {

        private final String key;
        private final Component label;
        private int width = BODY_WIDTH;
        private boolean labelVisible = true;
        private String initial = "";
        private int maxLength = 32;
        private TextDialogInput.@Nullable MultilineOptions multiline;

        Text(String key, Component label) {
            this.key = key;
            this.label = label;
        }

        @Override
        public Text width(int width) {
            this.width = DialogParts.checkWidth(width);
            return this;
        }

        @Override
        public Text labelVisible(boolean labelVisible) {
            this.labelVisible = labelVisible;
            return this;
        }

        @Override
        public Text initial(String initial) {
            this.initial = initial;
            return this;
        }

        @Override
        public Text maxLength(int maxLength) {
            this.maxLength = maxLength;
            return this;
        }

        @Override
        public Text multiline(TextDialogInput.@Nullable MultilineOptions multiline) {
            this.multiline = multiline;
            return this;
        }

        @Override
        public TextDialogInput build() {
            return new DialogParts.Text(key, width, label, labelVisible, initial, maxLength, multiline);
        }
    }

    static final class Listing implements DialogListType.Builder {

        private final RegistrySet<Dialog> dialogs;
        private @Nullable ActionButton exitAction;
        private int columns = COLUMNS;
        private int buttonWidth = BUTTON_WIDTH;

        Listing(RegistrySet<Dialog> dialogs) {
            this.dialogs = dialogs;
        }

        @Override
        public Listing exitAction(@Nullable ActionButton exitAction) {
            this.exitAction = exitAction;
            return this;
        }

        @Override
        public Listing columns(int columns) {
            this.columns = DialogParts.checkColumns(columns);
            return this;
        }

        @Override
        public Listing buttonWidth(int buttonWidth) {
            this.buttonWidth = DialogParts.checkWidth(buttonWidth);
            return this;
        }

        @Override
        public DialogListType build() {
            return new DialogParts.Listing(dialogs, exitAction, columns, buttonWidth);
        }
    }

    static final class Actions implements MultiActionType.Builder {

        private final List<ActionButton> actions;
        private @Nullable ActionButton exitAction;
        private int columns = COLUMNS;

        Actions(List<ActionButton> actions) {
            this.actions = List.copyOf(actions);
        }

        @Override
        public Actions exitAction(@Nullable ActionButton exitAction) {
            this.exitAction = exitAction;
            return this;
        }

        @Override
        public Actions columns(int columns) {
            this.columns = DialogParts.checkColumns(columns);
            return this;
        }

        @Override
        public MultiActionType build() {
            return new DialogParts.Actions(actions, exitAction, columns);
        }
    }
}
