// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit;

import net.minecraft.world.InteractionHand;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.EquipmentSlotGroup;

/** Equipment slot conversions under their CraftBukkit name. */
public final class CraftEquipmentSlot {

    private CraftEquipmentSlot() {
    }

    /** Returns the Bukkit slot of a Minecraft one. */
    public static EquipmentSlot getSlot(net.minecraft.world.entity.EquipmentSlot minecraft) {
        return switch (minecraft) {
            case MAINHAND -> EquipmentSlot.HAND;
            case OFFHAND -> EquipmentSlot.OFF_HAND;
            default -> EquipmentSlot.valueOf(minecraft.name());
        };
    }

    /** Returns the Minecraft slot of a Bukkit one. */
    public static net.minecraft.world.entity.EquipmentSlot getNMS(EquipmentSlot bukkit) {
        return switch (bukkit) {
            case HAND -> net.minecraft.world.entity.EquipmentSlot.MAINHAND;
            case OFF_HAND -> net.minecraft.world.entity.EquipmentSlot.OFFHAND;
            default -> net.minecraft.world.entity.EquipmentSlot.valueOf(bukkit.name());
        };
    }

    /** Returns the Bukkit slot group of a Minecraft one. */
    public static EquipmentSlotGroup getSlotGroup(net.minecraft.world.entity.EquipmentSlotGroup minecraft) {
        EquipmentSlotGroup found = EquipmentSlotGroup.getByName(minecraft.getSerializedName());
        if (found == null) {
            throw new IllegalArgumentException("Bukkit has no slot group " + minecraft);
        }
        return found;
    }

    /** Returns the Minecraft slot group of a Bukkit one. */
    public static net.minecraft.world.entity.EquipmentSlotGroup getNMSGroup(EquipmentSlotGroup bukkit) {
        for (net.minecraft.world.entity.EquipmentSlotGroup group : net.minecraft.world.entity.EquipmentSlotGroup.values()) {
            if (group.getSerializedName().equals(bukkit.toString())) {
                return group;
            }
        }
        throw new IllegalArgumentException("Minecraft has no slot group " + bukkit);
    }

    /** Returns the Bukkit slot of a hand. */
    public static EquipmentSlot getHand(InteractionHand hand) {
        return hand == InteractionHand.MAIN_HAND ? EquipmentSlot.HAND : EquipmentSlot.OFF_HAND;
    }

    /** Returns the hand of a slot. */
    public static InteractionHand getHand(EquipmentSlot slot) {
        return switch (slot) {
            case HAND -> InteractionHand.MAIN_HAND;
            case OFF_HAND -> InteractionHand.OFF_HAND;
            default -> throw new IllegalArgumentException("The slot " + slot + " is no hand");
        };
    }
}
