package dev.magnetite.bridge.vanilla;

import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.CodeElement;
import java.lang.classfile.CodeTransform;
import java.lang.classfile.Opcode;
import java.lang.classfile.instruction.InvokeInstruction;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import net.minecraft.network.chat.Component;
import net.minecraft.world.inventory.AbstractContainerMenu;
import org.bukkit.inventory.InventoryView;
import org.jspecify.annotations.Nullable;

/** Adds the title, the reach flag and the Bukkit view to Minecraft's menu classes, where plugins look for them. */
final class MenuMembers {

    private static final String MENU = "net/minecraft/world/inventory/AbstractContainerMenu";
    private static final String ANVIL = "net/minecraft/world/inventory/AnvilMenu";

    private static final String REACH = "checkReachable";
    private static final String TITLE = "title";
    private static final String VIEW = "bukkitView";
    private static final String GET_VIEW = "getBukkitView";

    private static final ClassDesc LINKS = ClassDesc.of("dev.magnetite.bridge.vanilla.MenuLink");
    private static final ClassDesc MENU_TYPE = ClassDesc.ofInternalName(MENU);
    private static final ClassDesc TEXT = ClassDesc.of("net.minecraft.network.chat.Component");
    private static final ClassDesc INVENTORY_VIEW = ClassDesc.of("org.bukkit.inventory.InventoryView");
    private static final ClassDesc ANVIL_VIEW = ClassDesc.of("org.bukkit.craftbukkit.inventory.view.CraftAnvilView");

    private MenuMembers() {
    }

    /** The added fields, found once the menu class loaded. */
    private static final class Fields {

        static final VarHandle TITLE_FIELD = find(TITLE, Component.class);
        static final VarHandle VIEW_FIELD = find(VIEW, InventoryView.class);

        private static VarHandle find(String name, Class<?> type) {
            try {
                return MethodHandles.publicLookup().findVarHandle(AbstractContainerMenu.class, name, type);
            } catch (ReflectiveOperationException e) {
                throw new ExceptionInInitializerError(e);
            }
        }
    }

    /** Adds the members to the classes before they load. */
    static void add(ClassPatch patch) {
        patch.add(MENU, MenuMembers::menu);
        patch.add(ANVIL, MenuMembers::anvil);
    }

    /** Returns the title of a menu, null when nothing set one. */
    static @Nullable Component title(AbstractContainerMenu menu) {
        return (Component) Fields.TITLE_FIELD.get(menu);
    }

    /** Sets the title of a menu. */
    static void title(AbstractContainerMenu menu, Component title) {
        Fields.TITLE_FIELD.set(menu, title);
    }

    /** Returns the view made for a menu, null before the first. */
    static @Nullable InventoryView view(AbstractContainerMenu menu) {
        return (InventoryView) Fields.VIEW_FIELD.get(menu);
    }

    /** Keeps the view made for a menu. */
    static void view(AbstractContainerMenu menu, InventoryView view) {
        Fields.VIEW_FIELD.set(menu, view);
    }

    /** Adds the fields and their accessors to the parent of every menu. */
    static byte[] menu(byte[] original) {
        ClassModel model = ClassFile.of().parse(original);
        ClassDesc owner = model.thisClass().asSymbol();
        ClassTransform members = ClassTransform.endHandler(type -> type
                .withField(REACH, ConstantDescs.CD_boolean, ClassFile.ACC_PUBLIC)
                .withField(TITLE, TEXT, ClassFile.ACC_PUBLIC)
                .withField(VIEW, INVENTORY_VIEW, ClassFile.ACC_PUBLIC)
                .withMethodBody("getTitle", MethodTypeDesc.of(TEXT), ClassFile.ACC_PUBLIC,
                        code -> code.aload(0).getfield(owner, TITLE, TEXT).areturn())
                .withMethodBody("setTitle", MethodTypeDesc.of(ConstantDescs.CD_void, TEXT), ClassFile.ACC_PUBLIC,
                        code -> code.aload(0).aload(1).putfield(owner, TITLE, TEXT).return_())
                .withMethodBody(GET_VIEW, MethodTypeDesc.of(INVENTORY_VIEW), ClassFile.ACC_PUBLIC,
                        code -> viewOf(code).areturn()));
        ClassTransform reach = ClassTransform.transformingMethodBodies(
                method -> method.methodName().equalsString(ConstantDescs.INIT_NAME),
                CodeTransform.ofStateful(() -> new ReachOn(owner)));
        return ClassFile.of().transformClass(model, reach.andThen(members));
    }

    /** Adds the getter that returns the anvil view. */
    static byte[] anvil(byte[] original) {
        ClassModel model = ClassFile.of().parse(original);
        return ClassFile.of().transformClass(model, ClassTransform.endHandler(type -> type
                .withMethodBody(GET_VIEW, MethodTypeDesc.of(ANVIL_VIEW), ClassFile.ACC_PUBLIC,
                        code -> viewOf(code).checkcast(ANVIL_VIEW).areturn())));
    }

    private static CodeBuilder viewOf(CodeBuilder code) {
        return code.aload(0).invokestatic(LINKS, "view", MethodTypeDesc.of(INVENTORY_VIEW, MENU_TYPE));
    }

    /** Switches the reach check on right after the call of the parent constructor. */
    private static final class ReachOn implements CodeTransform {

        private final ClassDesc owner;
        private boolean done;

        ReachOn(ClassDesc owner) {
            this.owner = owner;
        }

        @Override
        public void accept(CodeBuilder code, CodeElement element) {
            code.with(element);
            if (!done && element instanceof InvokeInstruction call && call.opcode() == Opcode.INVOKESPECIAL) {
                done = true;
                code.aload(0).iconst_1().putfield(owner, REACH, ConstantDescs.CD_boolean);
            }
        }
    }
}
