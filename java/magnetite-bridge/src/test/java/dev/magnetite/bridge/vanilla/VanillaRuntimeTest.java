package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.List;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.AnvilMenu;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.enchantment.Enchantments;
import org.bukkit.craftbukkit.inventory.view.CraftAnvilView;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;

/** Runs the real Minecraft classes with the registries of the Rust server. */
@Tag("vanilla")
class VanillaRuntimeTest {

    @BeforeAll
    static void start() {
        VanillaRuntime.start(List.of());
    }

    @Test
    void registriesHoldWhatRustSends() {
        assertTrue(VanillaRuntime.registries().lookupOrThrow(Registries.ENCHANTMENT)
                .get(Enchantments.SHARPNESS).isPresent());
    }

    @Test
    void stacksSurviveTheNetworkForm() {
        ItemStack sword = new ItemStack(BuiltInRegistries.ITEM.getValue(Identifier.withDefaultNamespace("diamond_sword")));
        sword.set(DataComponents.CUSTOM_NAME, Component.literal("Blade"));
        ItemStack back = Items.toMinecraft(Items.bytes(sword));
        assertTrue(ItemStack.matches(sword, back));
        assertEquals("Blade", back.getHoverName().getString());
        assertTrue(Items.toMinecraft(Items.bytes(ItemStack.EMPTY)).isEmpty());
    }

    @Test
    void menusHaveTheMembersPluginsUse() throws ReflectiveOperationException {
        assertNotNull(AbstractContainerMenu.class.getField("checkReachable"));
        assertNotNull(AbstractContainerMenu.class.getMethod("getBukkitView"));
        assertNotNull(AbstractContainerMenu.class.getMethod("getTitle"));
        assertEquals(CraftAnvilView.class, AnvilMenu.class.getDeclaredMethod("getBukkitView").getReturnType());
    }
}
