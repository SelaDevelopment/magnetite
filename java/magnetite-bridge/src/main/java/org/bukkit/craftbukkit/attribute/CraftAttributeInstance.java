// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.attribute;

import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.UUID;
import net.kyori.adventure.key.Key;
import net.minecraft.resources.Identifier;
import org.bukkit.NamespacedKey;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeInstance;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.craftbukkit.util.CraftNamespacedKey;
import org.bukkit.inventory.EquipmentSlotGroup;
import org.jspecify.annotations.Nullable;

/** A Bukkit attribute that works on a Minecraft one. */
public class CraftAttributeInstance implements AttributeInstance {

    private final net.minecraft.world.entity.ai.attributes.AttributeInstance handle;
    private final Attribute attribute;

    /** Creates the attribute. */
    public CraftAttributeInstance(net.minecraft.world.entity.ai.attributes.AttributeInstance handle,
            Attribute attribute) {
        this.handle = handle;
        this.attribute = attribute;
    }

    /** Returns the Minecraft modifier of a Bukkit one. */
    public static net.minecraft.world.entity.ai.attributes.AttributeModifier convert(AttributeModifier bukkit) {
        return new net.minecraft.world.entity.ai.attributes.AttributeModifier(
                CraftNamespacedKey.toMinecraft(bukkit.getKey()), bukkit.getAmount(),
                net.minecraft.world.entity.ai.attributes.AttributeModifier.Operation.values()[
                        bukkit.getOperation().ordinal()]);
    }

    /** Returns the Bukkit modifier of a Minecraft one. */
    public static AttributeModifier convert(net.minecraft.world.entity.ai.attributes.AttributeModifier minecraft) {
        return new AttributeModifier(CraftNamespacedKey.fromMinecraft(minecraft.id()), minecraft.amount(),
                AttributeModifier.Operation.values()[minecraft.operation().ordinal()], EquipmentSlotGroup.ANY);
    }

    private static Identifier id(Key key) {
        return Identifier.fromNamespaceAndPath(key.namespace(), key.value());
    }

    @Override
    public Attribute getAttribute() {
        return attribute;
    }

    @Override
    public double getBaseValue() {
        return handle.getBaseValue();
    }

    @Override
    public void setBaseValue(double value) {
        handle.setBaseValue(value);
    }

    @Override
    public Collection<AttributeModifier> getModifiers() {
        List<AttributeModifier> out = new ArrayList<>();
        handle.getModifiers().forEach(modifier -> out.add(convert(modifier)));
        return out;
    }

    @Override
    public @Nullable AttributeModifier getModifier(Key key) {
        var found = handle.getModifier(id(key));
        return found == null ? null : convert(found);
    }

    @Override
    public void removeModifier(Key key) {
        handle.removeModifier(id(key));
    }

    @Override
    @Deprecated(forRemoval = true, since = "1.21")
    @SuppressWarnings("removal")
    public @Nullable AttributeModifier getModifier(UUID uuid) {
        return getModifier(NamespacedKey.minecraft(uuid.toString()));
    }

    @Override
    @Deprecated(forRemoval = true, since = "1.21")
    @SuppressWarnings("removal")
    public void removeModifier(UUID uuid) {
        removeModifier(NamespacedKey.minecraft(uuid.toString()));
    }

    @Override
    public void addModifier(AttributeModifier modifier) {
        handle.addPermanentModifier(convert(modifier));
    }

    @Override
    public void addTransientModifier(AttributeModifier modifier) {
        handle.addTransientModifier(convert(modifier));
    }

    @Override
    public void removeModifier(AttributeModifier modifier) {
        removeModifier(modifier.getKey());
    }

    @Override
    public double getValue() {
        return handle.getValue();
    }

    @Override
    @Deprecated
    public double getDefaultValue() {
        return handle.getAttribute().value().getDefaultValue();
    }
}
