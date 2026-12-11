package io.papermc.paper.datacomponent.item;

import com.destroystokyo.paper.profile.PlayerProfile;
import com.google.common.base.Preconditions;
import io.papermc.paper.registry.set.RegistryKeySet;
import io.papermc.paper.text.Filtered;
import java.util.Map;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.util.TriState;
import org.bukkit.JukeboxSong;
import org.bukkit.block.BlockType;
import org.bukkit.damage.DamageType;
import org.bukkit.entity.EntityType;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.ItemType;
import org.bukkit.inventory.meta.trim.ArmorTrim;
import org.bukkit.map.MapCursor;
import org.jspecify.annotations.Nullable;

/** Paper item component service. */
public final class MagnetiteItemComponentTypes implements ItemComponentTypesBridge {

    /** Creates the service. Called by the service loader. */
    public MagnetiteItemComponentTypes() {
    }

    /** Builds block state properties, which the API builder cannot fill. */
    public static BlockItemDataProperties blockState(Map<String, String> properties) {
        ItemComponentValues.BlockStateBuilder b = new ItemComponentValues.BlockStateBuilder();
        properties.forEach(b::property);
        return b.build();
    }

    /** Reads the properties of a block state component value. */
    public static Map<String, String> blockStateProperties(BlockItemDataProperties value) {
        return value instanceof ItemComponentValues.BlockStateValue v ? v.properties() : Map.of();
    }

    @Override
    public ChargedProjectiles.Builder chargedProjectiles() {
        return new ItemComponentValues.ChargedProjectilesBuilder();
    }

    @Override
    public PotDecorations.Builder potDecorations() {
        return new ItemComponentValues.PotDecorationsBuilder();
    }

    @Override
    public ItemLore.Builder lore() {
        return new ItemComponentValues.LoreBuilder();
    }

    @Override
    public ItemEnchantments.Builder enchantments() {
        return new ItemComponentValues.EnchantmentsBuilder();
    }

    @Override
    public ItemAttributeModifiers.Builder modifiers() {
        return new ItemComponentValues.AttributeModifiersBuilder();
    }

    @Override
    public FoodProperties.Builder food() {
        return new ItemComponentValues.FoodBuilder();
    }

    @Override
    public DyedItemColor.Builder dyedItemColor() {
        return new ItemComponentValues.DyedItemColorBuilder();
    }

    @Override
    public PotionContents.Builder potionContents() {
        return new ItemComponentValues.PotionContentsBuilder();
    }

    @Override
    public BundleContents.Builder bundleContents() {
        return new ItemComponentValues.BundleContentsBuilder();
    }

    @Override
    public SuspiciousStewEffects.Builder suspiciousStewEffects() {
        return new ItemComponentValues.SuspiciousStewEffectsBuilder();
    }

    @Override
    public MapDecorations.Builder mapDecorations() {
        return new ItemComponentValues.MapDecorationsBuilder();
    }

    @Override
    public MapDecorations.DecorationEntry mapDecorationEntry(MapCursor.Type type, double x, double z, float rotation) {
        return new ItemComponentValues.DecorationValue(type, x, z, rotation);
    }

    @Override
    public SeededContainerLoot.Builder seededContainerLoot(Key lootTableKey) {
        return new ItemComponentValues.SeededContainerLootBuilder(lootTableKey);
    }

    @Override
    public WrittenBookContent.Builder writtenBookContent(Filtered<String> title, String author) {
        return new ItemComponentValues.WrittenBookBuilder(title, author);
    }

    @Override
    public WritableBookContent.Builder writeableBookContent() {
        return new ItemComponentValues.WritableBookBuilder();
    }

    @Override
    public ItemArmorTrim.Builder itemArmorTrim(ArmorTrim armorTrim) {
        return new ItemComponentValues.ArmorTrimBuilder(armorTrim);
    }

    @Override
    public LodestoneTracker.Builder lodestoneTracker() {
        return new ItemComponentValues.LodestoneTrackerBuilder();
    }

    @Override
    public Fireworks.Builder fireworks() {
        return new ItemComponentValues.FireworksBuilder();
    }

    @Override
    public ResolvableProfile resolvableProfile(PlayerProfile profile) {
        return new ItemComponentValues.ProfileBuilder().name(profile.getName()).uuid(profile.getId())
                .addProperties(profile.getProperties()).build();
    }

    @Override
    public ResolvableProfile.Builder resolvableProfile() {
        return new ItemComponentValues.ProfileBuilder();
    }

    @Override
    public ResolvableProfile.SkinPatchBuilder skinPatch() {
        return new ItemComponentValues.SkinPatchBuilder();
    }

    @Override
    public ResolvableProfile.SkinPatch emptySkinPatch() {
        return ItemComponentValues.EMPTY_SKIN;
    }

    @Override
    public BannerPatternLayers.Builder bannerPatternLayers() {
        return new ItemComponentValues.BannerPatternLayersBuilder();
    }

    @Override
    public BlockItemDataProperties.Builder blockItemStateProperties() {
        return new ItemComponentValues.BlockStateBuilder();
    }

    @Override
    public ItemContainerContents.Builder itemContainerContents() {
        return new ItemComponentValues.ContainerContentsBuilder();
    }

    @Override
    public JukeboxPlayable.Builder jukeboxPlayable(JukeboxSong song) {
        return new ItemComponentValues.JukeboxPlayableBuilder(song);
    }

    @Override
    public Tool.Builder tool() {
        return new ItemComponentValues.ToolBuilder();
    }

    @Override
    public Tool.Rule toolRule(RegistryKeySet<BlockType> blocks, @Nullable Float speed, TriState correctForDrops) {
        Preconditions.checkArgument(speed == null || speed > 0, "speed must be positive");
        return new ItemComponentValues.ToolRuleValue(blocks, speed, correctForDrops);
    }

    @Override
    public ItemAdventurePredicate.Builder itemAdventurePredicate() {
        return new ItemComponentValues.AdventurePredicateBuilder();
    }

    @Override
    public CustomModelData.Builder customModelData() {
        return new ItemComponentValues.CustomModelDataBuilder();
    }

    @Override
    public MapId mapId(int id) {
        return new ItemComponentValues.MapIdValue(id);
    }

    @Override
    public UseRemainder useRemainder(ItemStack stack) {
        Preconditions.checkArgument(stack != null && !stack.isEmpty(), "Item stack cannot be empty");
        return new ItemComponentValues.UseRemainderValue(stack.clone());
    }

    @Override
    public Consumable.Builder consumable() {
        return new ItemComponentValues.ConsumableBuilder();
    }

    @Override
    public UseCooldown.Builder useCooldown(float seconds) {
        return new ItemComponentValues.UseCooldownBuilder(seconds);
    }

    @Override
    public DamageResistant damageResistant(RegistryKeySet<DamageType> types) {
        return new ItemComponentValues.DamageResistantValue(types);
    }

    @Override
    public Enchantable enchantable(int level) {
        Preconditions.checkArgument(level > 0, "level must be positive");
        return new ItemComponentValues.EnchantableValue(level);
    }

    @Override
    public Repairable repairable(RegistryKeySet<ItemType> types) {
        return new ItemComponentValues.RepairableValue(types);
    }

    @Override
    public Equippable.Builder equippable(EquipmentSlot slot) {
        return new ItemComponentValues.EquippableBuilder(slot);
    }

    @Override
    public DeathProtection.Builder deathProtection() {
        return new ItemComponentValues.DeathProtectionBuilder();
    }

    @Override
    public OminousBottleAmplifier ominousBottleAmplifier(int amplifier) {
        Preconditions.checkArgument(amplifier >= 0 && amplifier <= 4, "amplifier must be between 0 and 4");
        return new ItemComponentValues.OminousBottleAmplifierValue(amplifier);
    }

    @Override
    public BlocksAttacks.Builder blocksAttacks() {
        return new ItemComponentValues.BlocksAttacksBuilder();
    }

    @Override
    public TooltipDisplay.Builder tooltipDisplay() {
        return new ItemComponentValues.TooltipDisplayBuilder();
    }

    @Override
    public Weapon.Builder weapon() {
        return new ItemComponentValues.WeaponBuilder();
    }

    @Override
    public KineticWeapon.Builder kineticWeapon() {
        return new ItemComponentValues.KineticWeaponBuilder();
    }

    @Override
    public KineticWeapon.Condition kineticWeaponCondition(int maxDurationTicks, float minSpeed, float minRelativeSpeed) {
        Preconditions.checkArgument(maxDurationTicks >= 0, "maxDurationTicks must be non-negative");
        return new ItemComponentValues.KineticConditionValue(maxDurationTicks, minSpeed, minRelativeSpeed);
    }

    @Override
    public UseEffects.Builder useEffects() {
        return new ItemComponentValues.UseEffectsBuilder();
    }

    @Override
    public PiercingWeapon.Builder piercingWeapon() {
        return new ItemComponentValues.PiercingWeaponBuilder();
    }

    @Override
    public AttackRange.Builder attackRange() {
        return new ItemComponentValues.AttackRangeBuilder();
    }

    @Override
    public SwingAnimation.Builder swingAnimation() {
        return new ItemComponentValues.SwingAnimationBuilder();
    }

    @Override
    public SulfurCubeContent sulfurCubeContent(ItemStack absorbedItem) {
        return new ItemComponentValues.SulfurCubeContentValue(absorbedItem.clone());
    }

    @Override
    public MobVisibility mobVisibility(RegistryKeySet<EntityType> targetingEntityTypes, float visibility) {
        Preconditions.checkArgument(visibility >= 0 && visibility <= 10, "visibility must be between 0 and 10");
        return new ItemComponentValues.MobVisibilityValue(targetingEntityTypes, visibility);
    }

    @Override
    public VillagerFood villagerFood(int nutrition) {
        Preconditions.checkArgument(nutrition > 0, "nutrition must be positive");
        return new ItemComponentValues.VillagerFoodValue(nutrition);
    }

    @Override
    public SignText.Builder signText() {
        return new ItemComponentValues.SignTextBuilder();
    }
}
