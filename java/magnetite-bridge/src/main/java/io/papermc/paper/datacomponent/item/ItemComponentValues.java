package io.papermc.paper.datacomponent.item;

import com.destroystokyo.paper.profile.PlayerProfile;
import com.destroystokyo.paper.profile.ProfileProperty;
import com.google.common.base.Preconditions;
import io.papermc.paper.block.BlockPredicate;
import io.papermc.paper.datacomponent.DataComponentType;
import io.papermc.paper.datacomponent.item.attribute.AttributeModifierDisplay;
import io.papermc.paper.datacomponent.item.blocksattacks.DamageReduction;
import io.papermc.paper.datacomponent.item.blocksattacks.ItemDamageFunction;
import io.papermc.paper.datacomponent.item.consumable.ConsumeEffect;
import io.papermc.paper.datacomponent.item.consumable.ItemUseAnimation;
import io.papermc.paper.potion.SuspiciousEffectEntry;
import io.papermc.paper.registry.set.RegistryKeySet;
import io.papermc.paper.text.Filtered;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.function.Consumer;
import net.kyori.adventure.inventory.Book;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.ComponentLike;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.Style;
import net.kyori.adventure.text.format.TextDecoration;
import net.kyori.adventure.text.object.PlayerHeadObjectContents;
import net.kyori.adventure.util.TriState;
import org.bukkit.Bukkit;
import org.bukkit.Color;
import org.bukkit.DyeColor;
import org.bukkit.FireworkEffect;
import org.bukkit.JukeboxSong;
import org.bukkit.Location;
import org.bukkit.Sound;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.block.BlockType;
import org.bukkit.block.banner.Pattern;
import org.bukkit.block.data.BlockData;
import org.bukkit.damage.DamageType;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.entity.EntityType;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.EquipmentSlotGroup;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.ItemType;
import org.bukkit.inventory.meta.trim.ArmorTrim;
import org.bukkit.map.MapCursor;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionType;
import org.bukkit.profile.PlayerTextures;
import org.jspecify.annotations.Nullable;

/** The item component values from the builders, with the same limits as vanilla codecs. */
@SuppressWarnings({"deprecation", "removal"})
final class ItemComponentValues {

    private static final Style LORE_STYLE = Style.style(NamedTextColor.DARK_PURPLE, TextDecoration.ITALIC);

    private ItemComponentValues() {
    }

    private static ItemStack stackCopy(ItemStack stack) {
        return Objects.requireNonNull(stack, "stack").clone();
    }

    private static List<ItemStack> stacks(List<ItemStack> stacks) {
        List<ItemStack> out = new ArrayList<>(stacks.size());
        for (ItemStack s : stacks) {
            out.add(stackCopy(s));
        }
        return Collections.unmodifiableList(out);
    }

    private static ItemStack nonEmpty(ItemStack stack) {
        Preconditions.checkArgument(stack != null && !stack.isEmpty(), "Item stack cannot be empty");
        return stack.clone();
    }

    // Attack range.

    record AttackRangeValue(float minReach, float maxReach, float minCreativeReach, float maxCreativeReach,
            float hitboxMargin, float mobFactor) implements AttackRange {
    }

    static final class AttackRangeBuilder implements AttackRange.Builder {
        private float minReach;
        private float maxReach = 3.0F;
        private float minCreativeReach;
        private float maxCreativeReach = 5.0F;
        private float hitboxMargin = 0.3F;
        private float mobFactor = 1.0F;

        private static float reach(float value) {
            Preconditions.checkArgument(value >= 0 && value <= 64, "reach must be between 0 and 64");
            return value;
        }

        @Override
        public AttackRange.Builder minReach(float minReach) {
            this.minReach = reach(minReach);
            return this;
        }

        @Override
        public AttackRange.Builder maxReach(float maxReach) {
            this.maxReach = reach(maxReach);
            return this;
        }

        @Override
        public AttackRange.Builder minCreativeReach(float minCreativeReach) {
            this.minCreativeReach = reach(minCreativeReach);
            return this;
        }

        @Override
        public AttackRange.Builder maxCreativeReach(float maxCreativeReach) {
            this.maxCreativeReach = reach(maxCreativeReach);
            return this;
        }

        @Override
        public AttackRange.Builder hitboxMargin(float hitboxMargin) {
            Preconditions.checkArgument(hitboxMargin >= 0 && hitboxMargin <= 1, "hitboxMargin must be between 0 and 1");
            this.hitboxMargin = hitboxMargin;
            return this;
        }

        @Override
        public AttackRange.Builder mobFactor(float mobFactor) {
            Preconditions.checkArgument(mobFactor >= 0 && mobFactor <= 2, "mobFactor must be between 0 and 2");
            this.mobFactor = mobFactor;
            return this;
        }

        @Override
        public AttackRange build() {
            return new AttackRangeValue(minReach, maxReach, minCreativeReach, maxCreativeReach, hitboxMargin, mobFactor);
        }
    }

    // Banner patterns.

    record BannerPatternLayersValue(List<Pattern> patterns) implements BannerPatternLayers {
    }

    static final class BannerPatternLayersBuilder implements BannerPatternLayers.Builder {
        private final List<Pattern> patterns = new ArrayList<>();

        @Override
        public BannerPatternLayers.Builder add(Pattern pattern) {
            patterns.add(Objects.requireNonNull(pattern, "pattern"));
            return this;
        }

        @Override
        public BannerPatternLayers.Builder addAll(List<Pattern> patterns) {
            patterns.forEach(this::add);
            return this;
        }

        @Override
        public BannerPatternLayers build() {
            return new BannerPatternLayersValue(List.copyOf(patterns));
        }
    }

    // Block state properties.

    record BlockStateValue(Map<String, String> properties) implements BlockItemDataProperties {

        @Override
        public BlockData createBlockData(BlockType blockType) {
            return applyTo(blockType.createBlockData());
        }

        @Override
        public BlockData applyTo(BlockData blockData) {
            // Like BlockItemStateProperties apply, only properties the block has change.
            String state = blockData.getAsString();
            int open = state.indexOf('[');
            if (open < 0 || properties.isEmpty()) {
                return blockData.clone();
            }
            Map<String, String> current = new LinkedHashMap<>();
            for (String part : state.substring(open + 1, state.length() - 1).split(",")) {
                int eq = part.indexOf('=');
                if (eq > 0) {
                    current.put(part.substring(0, eq), part.substring(eq + 1));
                }
            }
            for (Map.Entry<String, String> e : properties.entrySet()) {
                if (current.containsKey(e.getKey())) {
                    current.put(e.getKey(), e.getValue());
                }
            }
            StringBuilder out = new StringBuilder(state.substring(0, open)).append('[');
            boolean first = true;
            for (Map.Entry<String, String> e : current.entrySet()) {
                if (!first) {
                    out.append(',');
                }
                first = false;
                out.append(e.getKey()).append('=').append(e.getValue());
            }
            try {
                return Bukkit.createBlockData(out.append(']').toString());
            } catch (IllegalArgumentException invalid) {
                return blockData.clone();
            }
        }
    }

    static final class BlockStateBuilder implements BlockItemDataProperties.Builder {
        private final Map<String, String> properties = new LinkedHashMap<>();

        BlockStateBuilder property(String name, String value) {
            properties.put(name, value);
            return this;
        }

        @Override
        public BlockItemDataProperties build() {
            return new BlockStateValue(Collections.unmodifiableMap(new LinkedHashMap<>(properties)));
        }
    }

    // Blocks attacks.

    record BlocksAttacksValue(float blockDelaySeconds, float disableCooldownScale, List<DamageReduction> damageReductions,
            ItemDamageFunction itemDamage, @Nullable RegistryKeySet<DamageType> bypassedBy, @Nullable Sound blockSound,
            @Nullable Sound disableSound) implements BlocksAttacks {
    }

    static final class BlocksAttacksBuilder implements BlocksAttacks.Builder {
        private float blockDelaySeconds;
        private float disableCooldownScale = 1.0F;
        private final List<DamageReduction> damageReductions = new ArrayList<>();
        private ItemDamageFunction itemDamage = ItemDamageFunction.itemDamageFunction().build();
        private @Nullable RegistryKeySet<DamageType> bypassedBy;
        private @Nullable Sound blockSound;
        private @Nullable Sound disableSound;

        @Override
        public BlocksAttacks.Builder blockDelaySeconds(float delay) {
            Preconditions.checkArgument(delay >= 0, "delay must be non-negative");
            this.blockDelaySeconds = delay;
            return this;
        }

        @Override
        public BlocksAttacks.Builder disableCooldownScale(float scale) {
            Preconditions.checkArgument(scale >= 0, "scale must be non-negative");
            this.disableCooldownScale = scale;
            return this;
        }

        @Override
        public BlocksAttacks.Builder addDamageReduction(DamageReduction reduction) {
            damageReductions.add(Objects.requireNonNull(reduction, "reduction"));
            return this;
        }

        @Override
        public BlocksAttacks.Builder damageReductions(List<DamageReduction> reductions) {
            damageReductions.clear();
            reductions.forEach(this::addDamageReduction);
            return this;
        }

        @Override
        public BlocksAttacks.Builder itemDamage(ItemDamageFunction function) {
            this.itemDamage = Objects.requireNonNull(function, "function");
            return this;
        }

        @Override
        public BlocksAttacks.Builder bypassedBy(@Nullable RegistryKeySet<DamageType> bypassedBy) {
            this.bypassedBy = bypassedBy;
            return this;
        }

        @Override
        public BlocksAttacks.Builder blockSound(@Nullable Sound sound) {
            this.blockSound = sound;
            return this;
        }

        @Override
        public BlocksAttacks.Builder disableSound(@Nullable Sound sound) {
            this.disableSound = sound;
            return this;
        }

        @Override
        public BlocksAttacks build() {
            return new BlocksAttacksValue(blockDelaySeconds, disableCooldownScale, List.copyOf(damageReductions),
                    itemDamage, bypassedBy, blockSound, disableSound);
        }
    }

    // Bundles, crossbows and containers.

    record BundleContentsValue(List<ItemStack> contents) implements BundleContents {
        @Override
        public List<ItemStack> contents() {
            return stacks(contents);
        }
    }

    static final class BundleContentsBuilder implements BundleContents.Builder {
        private final List<ItemStack> contents = new ArrayList<>();

        @Override
        public BundleContents.Builder add(ItemStack stack) {
            contents.add(nonEmpty(stack));
            return this;
        }

        @Override
        public BundleContents.Builder addAll(List<ItemStack> stacks) {
            stacks.forEach(this::add);
            return this;
        }

        @Override
        public BundleContents build() {
            return new BundleContentsValue(stacks(contents));
        }
    }

    record ChargedProjectilesValue(List<ItemStack> projectiles) implements ChargedProjectiles {
        @Override
        public List<ItemStack> projectiles() {
            return stacks(projectiles);
        }
    }

    static final class ChargedProjectilesBuilder implements ChargedProjectiles.Builder {
        private final List<ItemStack> items = new ArrayList<>();

        @Override
        public ChargedProjectiles.Builder add(ItemStack item) {
            items.add(nonEmpty(item));
            return this;
        }

        @Override
        public ChargedProjectiles.Builder addAll(List<ItemStack> items) {
            items.forEach(this::add);
            return this;
        }

        @Override
        public ChargedProjectiles build() {
            return new ChargedProjectilesValue(stacks(items));
        }
    }

    record ContainerContentsValue(List<ItemStack> contents) implements ItemContainerContents {
        @Override
        public List<ItemStack> contents() {
            return stacks(contents);
        }
    }

    static final class ContainerContentsBuilder implements ItemContainerContents.Builder {
        private final List<ItemStack> contents = new ArrayList<>();

        @Override
        public ItemContainerContents.Builder add(ItemStack stack) {
            Preconditions.checkArgument(contents.size() < 256, "A container holds at most 256 stacks");
            contents.add(stack == null ? ItemStack.empty() : stack.clone());
            return this;
        }

        @Override
        public ItemContainerContents.Builder addAll(List<ItemStack> stacks) {
            stacks.forEach(this::add);
            return this;
        }

        @Override
        public ItemContainerContents build() {
            return new ContainerContentsValue(stacks(contents));
        }
    }

    // Consumable.

    record ConsumableValue(float consumeSeconds, ItemUseAnimation animation, @Nullable Sound sound, boolean hasConsumeParticles,
            List<ConsumeEffect> consumeEffects) implements Consumable {
        @Override
        public Consumable.Builder toBuilder() {
            return new ConsumableBuilder().consumeSeconds(consumeSeconds).animation(animation).sound(sound)
                    .hasConsumeParticles(hasConsumeParticles).effects(consumeEffects);
        }
    }

    static final class ConsumableBuilder implements Consumable.Builder {
        private float consumeSeconds = 1.6F;
        private ItemUseAnimation animation = ItemUseAnimation.EAT;
        private @Nullable Sound sound = Sound.ENTITY_GENERIC_EAT;
        private boolean hasConsumeParticles = true;
        private final List<ConsumeEffect> effects = new ArrayList<>();

        @Override
        public Consumable.Builder consumeSeconds(float consumeSeconds) {
            Preconditions.checkArgument(consumeSeconds >= 0, "consumeSeconds must be non-negative");
            this.consumeSeconds = consumeSeconds;
            return this;
        }

        @Override
        public Consumable.Builder animation(ItemUseAnimation animation) {
            this.animation = Objects.requireNonNull(animation, "animation");
            return this;
        }

        @Override
        public Consumable.Builder sound(@Nullable Sound sound) {
            this.sound = sound;
            return this;
        }

        @Override
        public Consumable.Builder hasConsumeParticles(boolean hasConsumeParticles) {
            this.hasConsumeParticles = hasConsumeParticles;
            return this;
        }

        @Override
        public Consumable.Builder effects(List<ConsumeEffect> effects) {
            this.effects.clear();
            return addEffects(effects);
        }

        @Override
        public Consumable.Builder addEffect(ConsumeEffect effect) {
            effects.add(Objects.requireNonNull(effect, "effect"));
            return this;
        }

        @Override
        public Consumable.Builder addEffects(List<ConsumeEffect> effects) {
            effects.forEach(this::addEffect);
            return this;
        }

        @Override
        public Consumable build() {
            return new ConsumableValue(consumeSeconds, animation, sound, hasConsumeParticles, List.copyOf(effects));
        }
    }

    // Custom model data.

    record CustomModelDataValue(List<Float> floats, List<Boolean> flags, List<String> strings, List<Color> colors)
            implements CustomModelData {
    }

    static final class CustomModelDataBuilder implements CustomModelData.Builder {
        private final List<Float> floats = new ArrayList<>();
        private final List<Boolean> flags = new ArrayList<>();
        private final List<String> strings = new ArrayList<>();
        private final List<Color> colors = new ArrayList<>();

        @Override
        public CustomModelData.Builder addFloat(float f) {
            floats.add(f);
            return this;
        }

        @Override
        public CustomModelData.Builder addFloats(List<Float> floats) {
            floats.forEach(f -> this.floats.add(Objects.requireNonNull(f, "float")));
            return this;
        }

        @Override
        public CustomModelData.Builder addFlag(boolean flag) {
            flags.add(flag);
            return this;
        }

        @Override
        public CustomModelData.Builder addFlags(List<Boolean> flags) {
            flags.forEach(f -> this.flags.add(Objects.requireNonNull(f, "flag")));
            return this;
        }

        @Override
        public CustomModelData.Builder addString(String string) {
            strings.add(Objects.requireNonNull(string, "string"));
            return this;
        }

        @Override
        public CustomModelData.Builder addStrings(List<String> strings) {
            strings.forEach(this::addString);
            return this;
        }

        @Override
        public CustomModelData.Builder addColor(Color color) {
            colors.add(Objects.requireNonNull(color, "color"));
            return this;
        }

        @Override
        public CustomModelData.Builder addColors(List<Color> colors) {
            colors.forEach(this::addColor);
            return this;
        }

        @Override
        public CustomModelData build() {
            return new CustomModelDataValue(List.copyOf(floats), List.copyOf(flags), List.copyOf(strings),
                    List.copyOf(colors));
        }
    }

    // Small single value components.

    record DamageResistantValue(RegistryKeySet<DamageType> types) implements DamageResistant {
    }

    record EnchantableValue(int value) implements Enchantable {
    }

    record RepairableValue(RegistryKeySet<ItemType> types) implements Repairable {
    }

    record MapIdValue(int id) implements MapId {
    }

    record OminousBottleAmplifierValue(int amplifier) implements OminousBottleAmplifier {
    }

    record VillagerFoodValue(int nutrition) implements VillagerFood {
    }

    record MobVisibilityValue(RegistryKeySet<EntityType> targetingEntityTypes, float visibility) implements MobVisibility {
    }

    record UseRemainderValue(ItemStack transformInto) implements UseRemainder {
        @Override
        public ItemStack transformInto() {
            return transformInto.clone();
        }
    }

    record SulfurCubeContentValue(ItemStack absorbedItem) implements SulfurCubeContent {
        @Override
        public ItemStack absorbedItem() {
            return absorbedItem.clone();
        }
    }

    // Death protection.

    record DeathProtectionValue(List<ConsumeEffect> deathEffects) implements DeathProtection {
    }

    static final class DeathProtectionBuilder implements DeathProtection.Builder {
        private final List<ConsumeEffect> effects = new ArrayList<>();

        @Override
        public DeathProtection.Builder addEffect(ConsumeEffect effect) {
            effects.add(Objects.requireNonNull(effect, "effect"));
            return this;
        }

        @Override
        public DeathProtection.Builder addEffects(List<ConsumeEffect> effects) {
            effects.forEach(this::addEffect);
            return this;
        }

        @Override
        public DeathProtection build() {
            return new DeathProtectionValue(List.copyOf(effects));
        }
    }

    // Dyed color.

    record DyedItemColorValue(Color color) implements DyedItemColor {
    }

    static final class DyedItemColorBuilder implements DyedItemColor.Builder {
        private Color color = Color.WHITE;

        @Override
        public DyedItemColor.Builder color(Color color) {
            this.color = Objects.requireNonNull(color, "color");
            return this;
        }

        @Override
        public DyedItemColor build() {
            return new DyedItemColorValue(color);
        }
    }

    // Equippable.

    record EquippableValue(EquipmentSlot slot, @Nullable Sound equipSound, @Nullable Key assetId, @Nullable Key cameraOverlay,
            @Nullable RegistryKeySet<EntityType> allowedEntities, boolean dispensable, boolean swappable,
            boolean damageOnHurt, boolean equipOnInteract, boolean canBeSheared, @Nullable Sound shearSound) implements Equippable {
        @Override
        public Equippable.Builder toBuilder() {
            return new EquippableBuilder(slot).equipSound(equipSound).assetId(assetId).cameraOverlay(cameraOverlay)
                    .allowedEntities(allowedEntities).dispensable(dispensable).swappable(swappable)
                    .damageOnHurt(damageOnHurt).equipOnInteract(equipOnInteract).canBeSheared(canBeSheared)
                    .shearSound(shearSound);
        }
    }

    static final class EquippableBuilder implements Equippable.Builder {
        private final EquipmentSlot slot;
        private @Nullable Sound equipSound = Sound.ITEM_ARMOR_EQUIP_GENERIC;
        private @Nullable Key assetId;
        private @Nullable Key cameraOverlay;
        private @Nullable RegistryKeySet<EntityType> allowedEntities;
        private boolean dispensable = true;
        private boolean swappable = true;
        private boolean damageOnHurt = true;
        private boolean equipOnInteract;
        private boolean canBeSheared;
        private @Nullable Sound shearSound = Sound.ITEM_SHEARS_SNIP;

        EquippableBuilder(EquipmentSlot slot) {
            this.slot = Objects.requireNonNull(slot, "slot");
        }

        @Override
        public Equippable.Builder equipSound(@Nullable Sound sound) {
            this.equipSound = sound;
            return this;
        }

        @Override
        public Equippable.Builder assetId(@Nullable Key assetId) {
            this.assetId = assetId;
            return this;
        }

        @Override
        public Equippable.Builder cameraOverlay(@Nullable Key cameraOverlay) {
            this.cameraOverlay = cameraOverlay;
            return this;
        }

        @Override
        public Equippable.Builder allowedEntities(@Nullable RegistryKeySet<EntityType> allowedEntities) {
            this.allowedEntities = allowedEntities;
            return this;
        }

        @Override
        public Equippable.Builder dispensable(boolean dispensable) {
            this.dispensable = dispensable;
            return this;
        }

        @Override
        public Equippable.Builder swappable(boolean swappable) {
            this.swappable = swappable;
            return this;
        }

        @Override
        public Equippable.Builder damageOnHurt(boolean damageOnHurt) {
            this.damageOnHurt = damageOnHurt;
            return this;
        }

        @Override
        public Equippable.Builder equipOnInteract(boolean equipOnInteract) {
            this.equipOnInteract = equipOnInteract;
            return this;
        }

        @Override
        public Equippable.Builder canBeSheared(boolean canBeSheared) {
            this.canBeSheared = canBeSheared;
            return this;
        }

        @Override
        public Equippable.Builder shearSound(@Nullable Sound shearSound) {
            this.shearSound = shearSound;
            return this;
        }

        @Override
        public Equippable build() {
            return new EquippableValue(slot, equipSound, assetId, cameraOverlay, allowedEntities, dispensable,
                    swappable, damageOnHurt, equipOnInteract, canBeSheared, shearSound);
        }
    }

    // Fireworks.

    record FireworksValue(List<FireworkEffect> effects, int flightDuration) implements Fireworks {
    }

    static final class FireworksBuilder implements Fireworks.Builder {
        private final List<FireworkEffect> effects = new ArrayList<>();
        private int flightDuration;

        @Override
        public Fireworks.Builder flightDuration(int duration) {
            Preconditions.checkArgument(duration >= 0 && duration <= 255, "duration must be between 0 and 255");
            this.flightDuration = duration;
            return this;
        }

        @Override
        public Fireworks.Builder addEffect(FireworkEffect effect) {
            Preconditions.checkArgument(effects.size() < 256, "A firework holds at most 256 explosions");
            effects.add(Objects.requireNonNull(effect, "effect"));
            return this;
        }

        @Override
        public Fireworks.Builder addEffects(List<FireworkEffect> effects) {
            effects.forEach(this::addEffect);
            return this;
        }

        @Override
        public Fireworks build() {
            return new FireworksValue(List.copyOf(effects), flightDuration);
        }
    }

    // Food.

    record FoodValue(int nutrition, float saturation, boolean canAlwaysEat) implements FoodProperties {
        @Override
        public FoodProperties.Builder toBuilder() {
            return new FoodBuilder().nutrition(nutrition).saturation(saturation).canAlwaysEat(canAlwaysEat);
        }
    }

    static final class FoodBuilder implements FoodProperties.Builder {
        private int nutrition;
        private float saturation;
        private boolean canAlwaysEat;

        @Override
        public FoodProperties.Builder canAlwaysEat(boolean canAlwaysEat) {
            this.canAlwaysEat = canAlwaysEat;
            return this;
        }

        @Override
        public FoodProperties.Builder saturation(float saturation) {
            this.saturation = saturation;
            return this;
        }

        @Override
        public FoodProperties.Builder nutrition(int nutrition) {
            Preconditions.checkArgument(nutrition >= 0, "nutrition must be non-negative");
            this.nutrition = nutrition;
            return this;
        }

        @Override
        public FoodProperties build() {
            return new FoodValue(nutrition, saturation, canAlwaysEat);
        }
    }

    // Adventure mode predicates.

    record AdventurePredicateValue(List<BlockPredicate> predicates) implements ItemAdventurePredicate {
    }

    static final class AdventurePredicateBuilder implements ItemAdventurePredicate.Builder {
        private final List<BlockPredicate> predicates = new ArrayList<>();

        @Override
        public ItemAdventurePredicate.Builder addPredicate(BlockPredicate predicate) {
            predicates.add(Objects.requireNonNull(predicate, "predicate"));
            return this;
        }

        @Override
        public ItemAdventurePredicate.Builder addPredicates(List<BlockPredicate> predicates) {
            predicates.forEach(this::addPredicate);
            return this;
        }

        @Override
        public ItemAdventurePredicate build() {
            return new AdventurePredicateValue(List.copyOf(predicates));
        }
    }

    // Armor trim.

    record ArmorTrimValue(ArmorTrim armorTrim) implements ItemArmorTrim {
    }

    static final class ArmorTrimBuilder implements ItemArmorTrim.Builder {
        private ArmorTrim armorTrim;

        ArmorTrimBuilder(ArmorTrim armorTrim) {
            this.armorTrim = Objects.requireNonNull(armorTrim, "armorTrim");
        }

        @Override
        public ItemArmorTrim.Builder armorTrim(ArmorTrim armorTrim) {
            this.armorTrim = Objects.requireNonNull(armorTrim, "armorTrim");
            return this;
        }

        @Override
        public ItemArmorTrim build() {
            return new ArmorTrimValue(armorTrim);
        }
    }

    // Attribute modifiers.

    record AttributeEntry(Attribute attribute, AttributeModifier modifier, AttributeModifierDisplay display)
            implements ItemAttributeModifiers.Entry {
    }

    record AttributeModifiersValue(List<ItemAttributeModifiers.Entry> modifiers) implements ItemAttributeModifiers {
    }

    static final class AttributeModifiersBuilder implements ItemAttributeModifiers.Builder {
        private final List<ItemAttributeModifiers.Entry> entries = new ArrayList<>();

        @Override
        public ItemAttributeModifiers.Builder addModifier(Attribute attribute, AttributeModifier modifier,
                EquipmentSlotGroup equipmentSlotGroup, AttributeModifierDisplay display) {
            Objects.requireNonNull(attribute, "attribute");
            Objects.requireNonNull(modifier, "modifier");
            AttributeModifier slotted = new AttributeModifier(modifier.getKey(), modifier.getAmount(),
                    modifier.getOperation(), Objects.requireNonNull(equipmentSlotGroup, "equipmentSlotGroup"));
            entries.add(new AttributeEntry(attribute, slotted, Objects.requireNonNull(display, "display")));
            return this;
        }

        @Override
        public ItemAttributeModifiers build() {
            return new AttributeModifiersValue(List.copyOf(entries));
        }
    }

    // Enchantments.

    record EnchantmentsValue(Map<Enchantment, Integer> enchantments) implements ItemEnchantments {
    }

    static final class EnchantmentsBuilder implements ItemEnchantments.Builder {
        private final Map<Enchantment, Integer> enchantments = new LinkedHashMap<>();

        @Override
        public ItemEnchantments.Builder add(Enchantment enchantment, int level) {
            Preconditions.checkArgument(level >= 1 && level <= 255, "level must be between 1 and 255, was %s", level);
            enchantments.put(Objects.requireNonNull(enchantment, "enchantment"), level);
            return this;
        }

        @Override
        public ItemEnchantments.Builder addAll(Map<Enchantment, Integer> enchantments) {
            enchantments.forEach(this::add);
            return this;
        }

        @Override
        public ItemEnchantments build() {
            return new EnchantmentsValue(Collections.unmodifiableMap(new LinkedHashMap<>(enchantments)));
        }
    }

    // Lore.

    record LoreValue(List<Component> lines) implements ItemLore {
        @Override
        public List<Component> styledLines() {
            List<Component> out = new ArrayList<>(lines.size());
            for (Component line : lines) {
                out.add(line.style(line.style().merge(LORE_STYLE, Style.Merge.Strategy.IF_ABSENT_ON_TARGET)));
            }
            return Collections.unmodifiableList(out);
        }
    }

    static final class LoreBuilder implements ItemLore.Builder {
        private final List<Component> lines = new ArrayList<>();

        @Override
        public ItemLore.Builder lines(List<? extends ComponentLike> lines) {
            this.lines.clear();
            return addLines(lines);
        }

        @Override
        public ItemLore.Builder addLine(ComponentLike line) {
            Preconditions.checkArgument(lines.size() < 256, "Lore holds at most 256 lines");
            lines.add(Objects.requireNonNull(line, "line").asComponent());
            return this;
        }

        @Override
        public ItemLore.Builder addLines(List<? extends ComponentLike> lines) {
            lines.forEach(this::addLine);
            return this;
        }

        @Override
        public ItemLore build() {
            return new LoreValue(List.copyOf(lines));
        }
    }

    // Jukebox.

    record JukeboxPlayableValue(JukeboxSong jukeboxSong) implements JukeboxPlayable {
    }

    static final class JukeboxPlayableBuilder implements JukeboxPlayable.Builder {
        private JukeboxSong song;

        JukeboxPlayableBuilder(JukeboxSong song) {
            this.song = Objects.requireNonNull(song, "song");
        }

        @Override
        public JukeboxPlayable.Builder jukeboxSong(JukeboxSong song) {
            this.song = Objects.requireNonNull(song, "song");
            return this;
        }

        @Override
        public JukeboxPlayable build() {
            return new JukeboxPlayableValue(song);
        }
    }

    // Kinetic weapon.

    record KineticConditionValue(int maxDurationTicks, float minSpeed, float minRelativeSpeed)
            implements KineticWeapon.Condition {
    }

    record KineticWeaponValue(int contactCooldownTicks, int delayTicks, KineticWeapon.@Nullable Condition dismountConditions,
            KineticWeapon.@Nullable Condition knockbackConditions, KineticWeapon.@Nullable Condition damageConditions,
            float forwardMovement, float damageMultiplier, @Nullable Sound sound, @Nullable Sound hitSound)
            implements KineticWeapon {
    }

    static final class KineticWeaponBuilder implements KineticWeapon.Builder {
        private int contactCooldownTicks = 10;
        private int delayTicks;
        private KineticWeapon.@Nullable Condition dismountConditions;
        private KineticWeapon.@Nullable Condition knockbackConditions;
        private KineticWeapon.@Nullable Condition damageConditions;
        private float forwardMovement;
        private float damageMultiplier = 1.0F;
        private @Nullable Sound sound;
        private @Nullable Sound hitSound;

        @Override
        public KineticWeapon.Builder contactCooldownTicks(int ticks) {
            Preconditions.checkArgument(ticks >= 0, "ticks must be non-negative");
            this.contactCooldownTicks = ticks;
            return this;
        }

        @Override
        public KineticWeapon.Builder delayTicks(int ticks) {
            Preconditions.checkArgument(ticks >= 0, "ticks must be non-negative");
            this.delayTicks = ticks;
            return this;
        }

        @Override
        public KineticWeapon.Builder dismountConditions(KineticWeapon.@Nullable Condition condition) {
            this.dismountConditions = condition;
            return this;
        }

        @Override
        public KineticWeapon.Builder knockbackConditions(KineticWeapon.@Nullable Condition condition) {
            this.knockbackConditions = condition;
            return this;
        }

        @Override
        public KineticWeapon.Builder damageConditions(KineticWeapon.@Nullable Condition condition) {
            this.damageConditions = condition;
            return this;
        }

        @Override
        public KineticWeapon.Builder forwardMovement(float forwardMovement) {
            this.forwardMovement = forwardMovement;
            return this;
        }

        @Override
        public KineticWeapon.Builder damageMultiplier(float damageMultiplier) {
            this.damageMultiplier = damageMultiplier;
            return this;
        }

        @Override
        public KineticWeapon.Builder sound(@Nullable Sound sound) {
            this.sound = sound;
            return this;
        }

        @Override
        public KineticWeapon.Builder hitSound(@Nullable Sound sound) {
            this.hitSound = sound;
            return this;
        }

        @Override
        public KineticWeapon build() {
            return new KineticWeaponValue(contactCooldownTicks, delayTicks, dismountConditions, knockbackConditions,
                    damageConditions, forwardMovement, damageMultiplier, sound, hitSound);
        }
    }

    // Lodestone tracker.

    record LodestoneTrackerValue(@Nullable Location location, boolean tracked) implements LodestoneTracker {
        @Override
        public @Nullable Location location() {
            return location == null ? null : location.clone();
        }
    }

    static final class LodestoneTrackerBuilder implements LodestoneTracker.Builder {
        private @Nullable Location location;
        private boolean tracked = true;

        @Override
        public LodestoneTracker.Builder location(@Nullable Location location) {
            this.location = location == null ? null : location.clone();
            return this;
        }

        @Override
        public LodestoneTracker.Builder tracked(boolean tracked) {
            this.tracked = tracked;
            return this;
        }

        @Override
        public LodestoneTracker build() {
            return new LodestoneTrackerValue(location, tracked);
        }
    }

    // Map decorations.

    record DecorationValue(MapCursor.Type type, double x, double z, float rotation)
            implements MapDecorations.DecorationEntry {
    }

    record MapDecorationsValue(Map<String, MapDecorations.DecorationEntry> decorations) implements MapDecorations {
        @Override
        public MapDecorations.@Nullable DecorationEntry decoration(String id) {
            return decorations.get(id);
        }
    }

    static final class MapDecorationsBuilder implements MapDecorations.Builder {
        private final Map<String, MapDecorations.DecorationEntry> entries = new LinkedHashMap<>();

        @Override
        public MapDecorations.Builder put(String id, MapDecorations.DecorationEntry entry) {
            entries.put(Objects.requireNonNull(id, "id"), Objects.requireNonNull(entry, "entry"));
            return this;
        }

        @Override
        public MapDecorations.Builder putAll(Map<String, MapDecorations.DecorationEntry> entries) {
            entries.forEach(this::put);
            return this;
        }

        @Override
        public MapDecorations build() {
            return new MapDecorationsValue(Collections.unmodifiableMap(new LinkedHashMap<>(entries)));
        }
    }

    // Piercing weapon.

    record PiercingWeaponValue(boolean dealsKnockback, boolean dismounts, @Nullable Sound sound, @Nullable Sound hitSound)
            implements PiercingWeapon {
    }

    static final class PiercingWeaponBuilder implements PiercingWeapon.Builder {
        private boolean dealsKnockback = true;
        private boolean dismounts;
        private @Nullable Sound sound;
        private @Nullable Sound hitSound;

        @Override
        public PiercingWeapon.Builder dealsKnockback(boolean dealsKnockback) {
            this.dealsKnockback = dealsKnockback;
            return this;
        }

        @Override
        public PiercingWeapon.Builder dismounts(boolean dismounts) {
            this.dismounts = dismounts;
            return this;
        }

        @Override
        public PiercingWeapon.Builder sound(@Nullable Sound sound) {
            this.sound = sound;
            return this;
        }

        @Override
        public PiercingWeapon.Builder hitSound(@Nullable Sound sound) {
            this.hitSound = sound;
            return this;
        }

        @Override
        public PiercingWeapon build() {
            return new PiercingWeaponValue(dealsKnockback, dismounts, sound, hitSound);
        }
    }

    // Pot decorations.

    record PotDecorationsValue(@Nullable ItemType back, @Nullable ItemType left, @Nullable ItemType right,
            @Nullable ItemType front) implements PotDecorations {
    }

    static final class PotDecorationsBuilder implements PotDecorations.Builder {
        private @Nullable ItemType back;
        private @Nullable ItemType left;
        private @Nullable ItemType right;
        private @Nullable ItemType front;

        @Override
        public PotDecorations.Builder back(@Nullable ItemType back) {
            this.back = back;
            return this;
        }

        @Override
        public PotDecorations.Builder left(@Nullable ItemType left) {
            this.left = left;
            return this;
        }

        @Override
        public PotDecorations.Builder right(@Nullable ItemType right) {
            this.right = right;
            return this;
        }

        @Override
        public PotDecorations.Builder front(@Nullable ItemType front) {
            this.front = front;
            return this;
        }

        @Override
        public PotDecorations build() {
            return new PotDecorationsValue(back, left, right, front);
        }
    }

    // Potion contents.

    record PotionContentsValue(@Nullable PotionType potion, @Nullable Color customColor, List<PotionEffect> customEffects,
            @Nullable String customName) implements PotionContents {

        @Override
        public List<PotionEffect> allEffects() {
            List<PotionEffect> out = new ArrayList<>();
            if (potion != null) {
                out.addAll(potion.getPotionEffects());
            }
            out.addAll(customEffects);
            return Collections.unmodifiableList(out);
        }

        @Override
        public Color computeEffectiveColor() {
            // Like PotionContents getColor, the custom color wins, else visible effects mix.
            if (customColor != null) {
                return customColor;
            }
            long r = 0;
            long g = 0;
            long b = 0;
            long weight = 0;
            for (PotionEffect e : allEffects()) {
                if (!e.hasParticles()) {
                    continue;
                }
                Color c = e.getType().getColor();
                int w = e.getAmplifier() + 1;
                r += (long) c.getRed() * w;
                g += (long) c.getGreen() * w;
                b += (long) c.getBlue() * w;
                weight += w;
            }
            if (weight == 0) {
                return Color.fromRGB(0x385DC6);
            }
            return Color.fromRGB((int) (r / weight), (int) (g / weight), (int) (b / weight));
        }
    }

    static final class PotionContentsBuilder implements PotionContents.Builder {
        private @Nullable PotionType potion;
        private @Nullable Color customColor;
        private @Nullable String customName;
        private final List<PotionEffect> effects = new ArrayList<>();

        @Override
        public PotionContents.Builder potion(@Nullable PotionType type) {
            this.potion = type;
            return this;
        }

        @Override
        public PotionContents.Builder customColor(@Nullable Color color) {
            this.customColor = color;
            return this;
        }

        @Override
        public PotionContents.Builder customName(@Nullable String name) {
            this.customName = name;
            return this;
        }

        @Override
        public PotionContents.Builder addCustomEffect(PotionEffect effect) {
            effects.add(Objects.requireNonNull(effect, "effect"));
            return this;
        }

        @Override
        public PotionContents.Builder addCustomEffects(List<PotionEffect> effects) {
            effects.forEach(this::addCustomEffect);
            return this;
        }

        @Override
        public PotionContents build() {
            return new PotionContentsValue(potion, customColor, List.copyOf(effects), customName);
        }
    }

    // Profiles.

    record SkinPatchValue(@Nullable Key body, @Nullable Key cape, @Nullable Key elytra,
            PlayerTextures.@Nullable SkinModel model) implements ResolvableProfile.SkinPatch {
    }

    static final class SkinPatchBuilder implements ResolvableProfile.SkinPatchBuilder {
        private @Nullable Key body;
        private @Nullable Key cape;
        private @Nullable Key elytra;
        private PlayerTextures.@Nullable SkinModel model;

        @Override
        public ResolvableProfile.SkinPatchBuilder body(@Nullable Key body) {
            this.body = body;
            return this;
        }

        @Override
        public ResolvableProfile.SkinPatchBuilder cape(@Nullable Key cape) {
            this.cape = cape;
            return this;
        }

        @Override
        public ResolvableProfile.SkinPatchBuilder elytra(@Nullable Key elytra) {
            this.elytra = elytra;
            return this;
        }

        @Override
        public ResolvableProfile.SkinPatchBuilder model(PlayerTextures.@Nullable SkinModel model) {
            this.model = model;
            return this;
        }

        @Override
        public ResolvableProfile.SkinPatch build() {
            return new SkinPatchValue(body, cape, elytra, model);
        }
    }

    static final ResolvableProfile.SkinPatch EMPTY_SKIN = new SkinPatchValue(null, null, null, null);

    record ProfileValue(@Nullable UUID uuid, @Nullable String name, Collection<ProfileProperty> properties,
            ResolvableProfile.SkinPatch skinPatch) implements ResolvableProfile {

        @Override
        public boolean dynamic() {
            // Like ResolvableProfile create, a name or an id alone with no properties resolves later.
            return properties.isEmpty() && (uuid == null) != (name == null);
        }

        @Override
        public CompletableFuture<PlayerProfile> resolve() {
            PlayerProfile profile = Bukkit.createProfile(uuid, name);
            profile.setProperties(properties);
            if (!dynamic()) {
                return CompletableFuture.completedFuture(profile);
            }
            return profile.update();
        }

        @Override
        public void applySkinToPlayerHeadContents(PlayerHeadObjectContents.Builder builder) {
            if (name != null) {
                builder.name(name);
            }
            if (uuid != null) {
                builder.id(uuid);
            }
            List<PlayerHeadObjectContents.ProfileProperty> props = new ArrayList<>();
            for (ProfileProperty p : properties) {
                props.add(p.getSignature() == null ? PlayerHeadObjectContents.property(p.getName(), p.getValue())
                        : PlayerHeadObjectContents.property(p.getName(), p.getValue(), p.getSignature()));
            }
            builder.profileProperties(props);
            if (skinPatch.body() != null) {
                builder.texture(skinPatch.body());
            }
        }
    }

    static final class ProfileBuilder implements ResolvableProfile.Builder {
        private @Nullable String name;
        private @Nullable UUID uuid;
        private final List<ProfileProperty> properties = new ArrayList<>();
        private ResolvableProfile.SkinPatch skinPatch = EMPTY_SKIN;

        @Override
        public ResolvableProfile.Builder name(@Nullable String name) {
            Preconditions.checkArgument(name == null || name.matches("^[!-~]{0,16}$"), "Invalid profile name %s", name);
            this.name = name;
            return this;
        }

        @Override
        public ResolvableProfile.Builder uuid(@Nullable UUID uuid) {
            this.uuid = uuid;
            return this;
        }

        @Override
        public ResolvableProfile.Builder addProperty(ProfileProperty property) {
            properties.add(Objects.requireNonNull(property, "property"));
            return this;
        }

        @Override
        public ResolvableProfile.Builder addProperties(Collection<ProfileProperty> properties) {
            properties.forEach(this::addProperty);
            return this;
        }

        @Override
        public ResolvableProfile.Builder skinPatch(ResolvableProfile.SkinPatch patch) {
            this.skinPatch = Objects.requireNonNull(patch, "patch");
            return this;
        }

        @Override
        public ResolvableProfile.Builder skinPatch(Consumer<ResolvableProfile.SkinPatchBuilder> configure) {
            SkinPatchBuilder b = new SkinPatchBuilder();
            configure.accept(b);
            this.skinPatch = b.build();
            return this;
        }

        @Override
        public ResolvableProfile build() {
            return new ProfileValue(uuid, name, List.copyOf(properties), skinPatch);
        }
    }

    // Seeded container loot.

    record SeededContainerLootValue(Key lootTable, long seed) implements SeededContainerLoot {
    }

    static final class SeededContainerLootBuilder implements SeededContainerLoot.Builder {
        private Key lootTable;
        private long seed;

        SeededContainerLootBuilder(Key lootTable) {
            this.lootTable = Objects.requireNonNull(lootTable, "lootTable");
        }

        @Override
        public SeededContainerLoot.Builder lootTable(Key key) {
            this.lootTable = Objects.requireNonNull(key, "key");
            return this;
        }

        @Override
        public SeededContainerLoot.Builder seed(long seed) {
            this.seed = seed;
            return this;
        }

        @Override
        public SeededContainerLoot build() {
            return new SeededContainerLootValue(lootTable, seed);
        }
    }

    // Sign text.

    record SignTextValue(List<Component> lines, DyeColor color, boolean hasGlowingText) implements SignText {
        @Override
        public SignText.Builder toBuilder() {
            return new SignTextBuilder().lines(lines).color(color).hasGlowingText(hasGlowingText);
        }
    }

    static final class SignTextBuilder implements SignText.Builder {
        private final Component[] lines = {Component.empty(), Component.empty(), Component.empty(), Component.empty()};
        private DyeColor color = DyeColor.BLACK;
        private boolean glowing;

        @Override
        public SignText.Builder lines(List<? extends ComponentLike> lines) {
            Preconditions.checkArgument(lines.size() == 4, "A sign side has 4 lines");
            for (int i = 0; i < 4; i++) {
                line(i, lines.get(i));
            }
            return this;
        }

        @Override
        public SignText.Builder line(int index, ComponentLike line) {
            Preconditions.checkElementIndex(index, 4, "line");
            lines[index] = Objects.requireNonNull(line, "line").asComponent();
            return this;
        }

        @Override
        public SignText.Builder color(DyeColor color) {
            this.color = Objects.requireNonNull(color, "color");
            return this;
        }

        @Override
        public SignText.Builder hasGlowingText(boolean hasGlowingText) {
            this.glowing = hasGlowingText;
            return this;
        }

        @Override
        public SignText build() {
            return new SignTextValue(List.of(lines), color, glowing);
        }
    }

    // Suspicious stew.

    record SuspiciousStewEffectsValue(List<SuspiciousEffectEntry> effects) implements SuspiciousStewEffects {
    }

    static final class SuspiciousStewEffectsBuilder implements SuspiciousStewEffects.Builder {
        private final List<SuspiciousEffectEntry> effects = new ArrayList<>();

        @Override
        public SuspiciousStewEffects.Builder add(SuspiciousEffectEntry entry) {
            effects.add(Objects.requireNonNull(entry, "entry"));
            return this;
        }

        @Override
        public SuspiciousStewEffects.Builder addAll(Collection<SuspiciousEffectEntry> entries) {
            entries.forEach(this::add);
            return this;
        }

        @Override
        public SuspiciousStewEffects build() {
            return new SuspiciousStewEffectsValue(List.copyOf(effects));
        }
    }

    // Swing animation.

    record SwingAnimationValue(SwingAnimation.Animation type, int duration) implements SwingAnimation {
    }

    static final class SwingAnimationBuilder implements SwingAnimation.Builder {
        private SwingAnimation.Animation type = SwingAnimation.Animation.WHACK;
        private int duration = 6;

        @Override
        public SwingAnimation.Builder type(SwingAnimation.Animation type) {
            this.type = Objects.requireNonNull(type, "type");
            return this;
        }

        @Override
        public SwingAnimation.Builder duration(int duration) {
            Preconditions.checkArgument(duration >= 0, "duration must be non-negative");
            this.duration = duration;
            return this;
        }

        @Override
        public SwingAnimation build() {
            return new SwingAnimationValue(type, duration);
        }
    }

    // Tool.

    record ToolRuleValue(RegistryKeySet<BlockType> blocks, @Nullable Float speed, TriState correctForDrops)
            implements Tool.Rule {
    }

    record ToolValue(float defaultMiningSpeed, int damagePerBlock, List<Tool.Rule> rules,
            boolean canDestroyBlocksInCreative) implements Tool {
    }

    static final class ToolBuilder implements Tool.Builder {
        private float defaultMiningSpeed = 1.0F;
        private int damagePerBlock = 1;
        private final List<Tool.Rule> rules = new ArrayList<>();
        private boolean canDestroyBlocksInCreative = true;

        @Override
        public Tool.Builder damagePerBlock(int damage) {
            Preconditions.checkArgument(damage >= 0, "damage must be non-negative");
            this.damagePerBlock = damage;
            return this;
        }

        @Override
        public Tool.Builder defaultMiningSpeed(float miningSpeed) {
            this.defaultMiningSpeed = miningSpeed;
            return this;
        }

        @Override
        public Tool.Builder addRule(Tool.Rule rule) {
            rules.add(Objects.requireNonNull(rule, "rule"));
            return this;
        }

        @Override
        public Tool.Builder canDestroyBlocksInCreative(boolean canDestroyBlocksInCreative) {
            this.canDestroyBlocksInCreative = canDestroyBlocksInCreative;
            return this;
        }

        @Override
        public Tool.Builder addRules(Collection<Tool.Rule> rules) {
            rules.forEach(this::addRule);
            return this;
        }

        @Override
        public Tool build() {
            return new ToolValue(defaultMiningSpeed, damagePerBlock, List.copyOf(rules), canDestroyBlocksInCreative);
        }
    }

    // Tooltip display.

    record TooltipDisplayValue(boolean splitLines, boolean hideTooltip, Set<DataComponentType> hiddenComponents)
            implements TooltipDisplay {
    }

    static final class TooltipDisplayBuilder implements TooltipDisplay.Builder {
        private boolean splitLines = true;
        private boolean hide;
        private final Set<DataComponentType> hidden = new LinkedHashSet<>();

        @Override
        public TooltipDisplay.Builder splitLines(boolean splitLines) {
            this.splitLines = splitLines;
            return this;
        }

        @Override
        public TooltipDisplay.Builder hideTooltip(boolean hide) {
            this.hide = hide;
            return this;
        }

        @Override
        public TooltipDisplay.Builder addHiddenComponents(DataComponentType... components) {
            hidden.addAll(Arrays.asList(components));
            return this;
        }

        @Override
        public TooltipDisplay.Builder hiddenComponents(Set<DataComponentType> components) {
            hidden.clear();
            hidden.addAll(components);
            return this;
        }

        @Override
        public TooltipDisplay.Builder hiddenComponents(RegistryKeySet<DataComponentType> components) {
            hidden.clear();
            hidden.addAll(components.resolve());
            return this;
        }

        @Override
        public TooltipDisplay build() {
            return new TooltipDisplayValue(splitLines, hide, Collections.unmodifiableSet(new LinkedHashSet<>(hidden)));
        }
    }

    // Use cooldown and use effects.

    record UseCooldownValue(float seconds, @Nullable Key cooldownGroup) implements UseCooldown {
    }

    static final class UseCooldownBuilder implements UseCooldown.Builder {
        private final float seconds;
        private @Nullable Key cooldownGroup;

        UseCooldownBuilder(float seconds) {
            Preconditions.checkArgument(seconds > 0, "seconds must be positive");
            this.seconds = seconds;
        }

        @Override
        public UseCooldown.Builder cooldownGroup(@Nullable Key key) {
            this.cooldownGroup = key;
            return this;
        }

        @Override
        public UseCooldown build() {
            return new UseCooldownValue(seconds, cooldownGroup);
        }
    }

    record UseEffectsValue(boolean canSprint, boolean interactVibrations, float speedMultiplier) implements UseEffects {
    }

    static final class UseEffectsBuilder implements UseEffects.Builder {
        private boolean canSprint;
        private boolean interactVibrations = true;
        private float speedMultiplier = 0.2F;

        @Override
        public UseEffects.Builder canSprint(boolean canSprint) {
            this.canSprint = canSprint;
            return this;
        }

        @Override
        public UseEffects.Builder interactVibrations(boolean interactVibrations) {
            this.interactVibrations = interactVibrations;
            return this;
        }

        @Override
        public UseEffects.Builder speedMultiplier(float speedMultiplier) {
            Preconditions.checkArgument(speedMultiplier >= 0 && speedMultiplier <= 1,
                    "speedMultiplier must be between 0 and 1");
            this.speedMultiplier = speedMultiplier;
            return this;
        }

        @Override
        public UseEffects build() {
            return new UseEffectsValue(canSprint, interactVibrations, speedMultiplier);
        }
    }

    // Weapon.

    record WeaponValue(int itemDamagePerAttack, float disableBlockingForSeconds) implements Weapon {
    }

    static final class WeaponBuilder implements Weapon.Builder {
        private int itemDamagePerAttack = 1;
        private float disableBlockingForSeconds;

        @Override
        public Weapon.Builder itemDamagePerAttack(int damage) {
            Preconditions.checkArgument(damage >= 0, "damage must be non-negative");
            this.itemDamagePerAttack = damage;
            return this;
        }

        @Override
        public Weapon.Builder disableBlockingForSeconds(float seconds) {
            Preconditions.checkArgument(seconds >= 0, "seconds must be non-negative");
            this.disableBlockingForSeconds = seconds;
            return this;
        }

        @Override
        public Weapon build() {
            return new WeaponValue(itemDamagePerAttack, disableBlockingForSeconds);
        }
    }

    // Books.

    record WritableBookValue(List<Filtered<String>> pages) implements WritableBookContent {
        @Override
        public Book asBook() {
            List<Component> out = new ArrayList<>(pages.size());
            for (Filtered<String> page : pages) {
                out.add(Component.text(page.raw()));
            }
            return Book.builder().pages(out).build();
        }
    }

    static final class WritableBookBuilder implements WritableBookContent.Builder {
        private final List<Filtered<String>> pages = new ArrayList<>();

        @Override
        public WritableBookContent.Builder addPage(String page) {
            return addFilteredPage(Filtered.of(page, null));
        }

        @Override
        public WritableBookContent.Builder addPages(List<String> pages) {
            pages.forEach(this::addPage);
            return this;
        }

        @Override
        public WritableBookContent.Builder addFilteredPage(Filtered<String> page) {
            Preconditions.checkArgument(pages.size() < 100, "A book holds at most 100 pages");
            Preconditions.checkArgument(page.raw().length() <= 1024, "A page holds at most 1024 characters");
            pages.add(page);
            return this;
        }

        @Override
        public WritableBookContent.Builder addFilteredPages(List<Filtered<String>> pages) {
            pages.forEach(this::addFilteredPage);
            return this;
        }

        @Override
        public WritableBookContent build() {
            return new WritableBookValue(List.copyOf(pages));
        }
    }

    record WrittenBookValue(Filtered<String> title, String author, int generation, List<Filtered<Component>> pages,
            boolean resolved) implements WrittenBookContent {
        @Override
        public Book asBook() {
            List<Component> out = new ArrayList<>(pages.size());
            for (Filtered<Component> page : pages) {
                out.add(page.raw());
            }
            return Book.builder().title(Component.text(title.raw())).author(Component.text(author)).pages(out).build();
        }
    }

    static final class WrittenBookBuilder implements WrittenBookContent.Builder {
        private Filtered<String> title;
        private String author;
        private int generation;
        private boolean resolved;
        private final List<Filtered<Component>> pages = new ArrayList<>();

        WrittenBookBuilder(Filtered<String> title, String author) {
            this.title = checkTitle(title);
            this.author = Objects.requireNonNull(author, "author");
        }

        private static Filtered<String> checkTitle(Filtered<String> title) {
            Preconditions.checkArgument(title.raw().length() <= 32, "A title holds at most 32 characters");
            return title;
        }

        @Override
        public WrittenBookContent.Builder title(String title) {
            return filteredTitle(Filtered.of(title, null));
        }

        @Override
        public WrittenBookContent.Builder filteredTitle(Filtered<String> title) {
            this.title = checkTitle(title);
            return this;
        }

        @Override
        public WrittenBookContent.Builder author(String author) {
            this.author = Objects.requireNonNull(author, "author");
            return this;
        }

        @Override
        public WrittenBookContent.Builder generation(int generation) {
            Preconditions.checkArgument(generation >= 0 && generation <= 3, "generation must be between 0 and 3");
            this.generation = generation;
            return this;
        }

        @Override
        public WrittenBookContent.Builder resolved(boolean resolved) {
            this.resolved = resolved;
            return this;
        }

        @Override
        public WrittenBookContent.Builder addPage(ComponentLike page) {
            pages.add(Filtered.of(page.asComponent(), null));
            return this;
        }

        @Override
        public WrittenBookContent.Builder addPages(List<? extends ComponentLike> pages) {
            pages.forEach(this::addPage);
            return this;
        }

        @Override
        public WrittenBookContent.Builder addFilteredPage(Filtered<? extends ComponentLike> page) {
            ComponentLike filtered = page.filtered();
            pages.add(Filtered.of(page.raw().asComponent(), filtered == null ? null : filtered.asComponent()));
            return this;
        }

        @Override
        public WrittenBookContent.Builder addFilteredPages(List<Filtered<? extends ComponentLike>> pages) {
            pages.forEach(this::addFilteredPage);
            return this;
        }

        @Override
        public WrittenBookContent build() {
            return new WrittenBookValue(title, author, generation, List.copyOf(pages), resolved);
        }
    }
}
