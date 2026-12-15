package dev.magnetite.bridge.dialog;

import dev.magnetite.bridge.server.ClickCallbacks;
import io.papermc.paper.dialog.Dialog;
import io.papermc.paper.registry.data.dialog.ActionButton;
import io.papermc.paper.registry.data.dialog.DialogBase;
import io.papermc.paper.registry.data.dialog.DialogInstancesProvider;
import io.papermc.paper.registry.data.dialog.action.DialogAction;
import io.papermc.paper.registry.data.dialog.action.DialogActionCallback;
import io.papermc.paper.registry.data.dialog.body.ItemDialogBody;
import io.papermc.paper.registry.data.dialog.body.PlainMessageDialogBody;
import io.papermc.paper.registry.data.dialog.input.BooleanDialogInput;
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
import net.kyori.adventure.text.event.ClickCallback;
import net.kyori.adventure.text.event.ClickEvent;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The DialogInstancesProvider service paper-api loads, which makes the parts of dialogs. */
public final class MagnetiteDialogs implements DialogInstancesProvider {

    // The button of a notice that names none.
    private static final ActionButton OK = new DialogParts.Button(Component.translatable("gui.ok"), null,
            DialogBuilders.BUTTON_WIDTH, null);

    /** Creates the service. Called by the service loader. */
    public MagnetiteDialogs() {
    }

    @Override
    public DialogBase.Builder dialogBaseBuilder(Component title) {
        return new DialogBuilders.Base(title);
    }

    @Override
    public ActionButton.Builder actionButtonBuilder(Component label) {
        return new DialogBuilders.Button(label);
    }

    @Override
    public DialogAction.CustomClickAction register(DialogActionCallback callback, ClickCallback.Options options) {
        return new DialogParts.Custom(ClickCallbacks.DIALOG_CLICK, ClickCallbacks.addDialog(callback, options));
    }

    @Override
    public DialogAction.StaticAction staticAction(ClickEvent<?> value) {
        return new DialogParts.Static(value);
    }

    @Override
    public DialogAction.CommandTemplateAction commandTemplate(String template) {
        return new DialogParts.Template(template);
    }

    @Override
    public DialogAction.CustomClickAction customClick(Key id, @Nullable BinaryTagHolder additions) {
        return new DialogParts.Custom(id, additions);
    }

    @Override
    public ItemDialogBody.Builder itemDialogBodyBuilder(ItemStack itemStack) {
        return new DialogBuilders.Item(itemStack);
    }

    @Override
    public PlainMessageDialogBody plainMessageDialogBody(Component component) {
        return plainMessageDialogBody(component, DialogBuilders.BODY_WIDTH);
    }

    @Override
    public PlainMessageDialogBody plainMessageDialogBody(Component component, int width) {
        return new DialogParts.Message(component, width);
    }

    @Override
    public BooleanDialogInput.Builder booleanBuilder(String key, Component label) {
        return new DialogBuilders.Bool(key, label);
    }

    @Override
    public NumberRangeDialogInput.Builder numberRangeBuilder(String key, Component label, float start, float end) {
        return new DialogBuilders.Range(key, label, start, end);
    }

    @Override
    public SingleOptionDialogInput.Builder singleOptionBuilder(String key, Component label,
            List<SingleOptionDialogInput.OptionEntry> entries) {
        return new DialogBuilders.Options(key, label, entries);
    }

    @Override
    public SingleOptionDialogInput.OptionEntry singleOptionEntry(String id, @Nullable Component display,
            boolean initial) {
        return new DialogParts.Choice(id, display, initial);
    }

    @Override
    public TextDialogInput.Builder textBuilder(String key, Component label) {
        return new DialogBuilders.Text(key, label);
    }

    @Override
    public TextDialogInput.MultilineOptions multilineOptions(@Nullable Integer maxLines, @Nullable Integer height) {
        return new DialogParts.Lines(maxLines, height);
    }

    @Override
    public ConfirmationType confirmation(ActionButton yesButton, ActionButton noButton) {
        return new DialogParts.Confirmation(yesButton, noButton);
    }

    @Override
    public DialogListType.Builder dialogList(RegistrySet<Dialog> dialogs) {
        return new DialogBuilders.Listing(dialogs);
    }

    @Override
    public MultiActionType.Builder multiAction(List<ActionButton> actions) {
        return new DialogBuilders.Actions(actions);
    }

    @Override
    public NoticeType notice() {
        return notice(OK);
    }

    @Override
    public NoticeType notice(ActionButton action) {
        return new DialogParts.Notice(action);
    }

    @Override
    public ServerLinksType serverLinks(@Nullable ActionButton exitAction, int columns, int buttonWidth) {
        return new DialogParts.Links(exitAction, columns, buttonWidth);
    }
}
