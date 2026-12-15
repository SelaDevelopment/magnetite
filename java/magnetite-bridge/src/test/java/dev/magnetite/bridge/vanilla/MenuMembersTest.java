package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.io.InputStream;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.instruction.FieldInstruction;
import java.util.List;
import java.util.stream.Stream;
import org.junit.jupiter.api.Test;

/** Checks the members added to Minecraft's menu classes on a class of the test. */
class MenuMembersTest {

    /** Stands in for a menu class. */
    public static class Plain {
        /** Returns a value that must survive. */
        public int value() {
            return 7;
        }
    }

    private static byte[] plain() throws IOException {
        try (InputStream in = Plain.class.getResourceAsStream("MenuMembersTest$Plain.class")) {
            return in.readAllBytes();
        }
    }

    private static Stream<String> methods(ClassModel model) {
        return model.methods().stream()
                .map(method -> method.methodName().stringValue() + method.methodType().stringValue());
    }

    @Test
    void menusGetATitleAReachFlagAndAView() throws IOException {
        ClassModel menu = ClassFile.of().parse(MenuMembers.menu(plain()));
        assertEquals(List.of("checkReachable", "title", "bukkitView"),
                menu.fields().stream().map(field -> field.fieldName().stringValue()).toList());
        List<String> methods = methods(menu).toList();
        assertTrue(methods.containsAll(List.of("value()I", "getTitle()Lnet/minecraft/network/chat/Component;",
                "setTitle(Lnet/minecraft/network/chat/Component;)V",
                "getBukkitView()Lorg/bukkit/inventory/InventoryView;")), methods::toString);
        assertEquals(1, menu.methods().stream().filter(method -> method.methodName().equalsString("<init>"))
                .flatMap(method -> method.code().orElseThrow().elementStream())
                .filter(element -> element instanceof FieldInstruction field && field.name().equalsString("checkReachable"))
                .count());
    }

    @Test
    void anvilsReturnTheirOwnView() throws IOException {
        ClassModel anvil = ClassFile.of().parse(MenuMembers.anvil(plain()));
        assertTrue(methods(anvil)
                .anyMatch("getBukkitView()Lorg/bukkit/craftbukkit/inventory/view/CraftAnvilView;"::equals));
    }
}
