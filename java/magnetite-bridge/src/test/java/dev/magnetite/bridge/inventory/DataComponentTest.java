package dev.magnetite.bridge.inventory;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.profile.ProfileProperty;
import dev.magnetite.bridge.NativeTable;
import dev.magnetite.bridge.nbt.Nbt;
import io.papermc.paper.block.BlockPredicate;
import io.papermc.paper.datacomponent.DataComponentType;
import io.papermc.paper.datacomponent.DataComponentTypes;
import io.papermc.paper.datacomponent.item.AttackRange;
import io.papermc.paper.datacomponent.item.BlocksAttacks;
import io.papermc.paper.datacomponent.item.Consumable;
import io.papermc.paper.datacomponent.item.CustomModelData;
import io.papermc.paper.datacomponent.item.Equippable;
import io.papermc.paper.datacomponent.item.FoodProperties;
import io.papermc.paper.datacomponent.item.ItemAdventurePredicate;
import io.papermc.paper.datacomponent.item.ItemArmorTrim;
import io.papermc.paper.datacomponent.item.ItemAttributeModifiers;
import io.papermc.paper.datacomponent.item.ItemEnchantments;
import io.papermc.paper.datacomponent.item.ItemLore;
import io.papermc.paper.datacomponent.item.KineticWeapon;
import io.papermc.paper.datacomponent.item.MapDecorations;
import io.papermc.paper.datacomponent.item.PotionContents;
import io.papermc.paper.datacomponent.item.ResolvableProfile;
import io.papermc.paper.datacomponent.item.SignText;
import io.papermc.paper.datacomponent.item.Tool;
import io.papermc.paper.datacomponent.item.TooltipDisplay;
import io.papermc.paper.datacomponent.item.UseCooldown;
import io.papermc.paper.datacomponent.item.WritableBookContent;
import io.papermc.paper.datacomponent.item.WrittenBookContent;
import io.papermc.paper.datacomponent.item.attribute.AttributeModifierDisplay;
import io.papermc.paper.datacomponent.item.blocksattacks.DamageReduction;
import io.papermc.paper.datacomponent.item.blocksattacks.ItemDamageFunction;
import io.papermc.paper.datacomponent.item.consumable.ConsumeEffect;
import io.papermc.paper.datacomponent.item.consumable.ItemUseAnimation;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.keys.DataComponentTypeKeys;
import io.papermc.paper.registry.set.RegistrySet;
import io.papermc.paper.registry.tag.Tag;
import io.papermc.paper.text.Filtered;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.TextDecoration;
import net.kyori.adventure.util.TriState;
import org.bukkit.Color;
import org.bukkit.DyeColor;
import org.bukkit.MusicInstrument;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.Sound;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.entity.Fox;
import org.bukkit.entity.Rabbit;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.EquipmentSlotGroup;
import org.bukkit.inventory.ItemRarity;
import org.bukkit.inventory.meta.trim.ArmorTrim;
import org.bukkit.inventory.meta.trim.TrimMaterial;
import org.bukkit.inventory.meta.trim.TrimPattern;
import org.bukkit.map.MapCursor;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.potion.PotionType;
import org.bukkit.profile.PlayerTextures;
import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;

/** The Paper data component types. */
@SuppressWarnings("restricted")
class DataComponentTest {

    private static Object previous;
    private static Field current;

    @BeforeAll
    static void install() throws Exception {
        current = NativeTable.class.getDeclaredField("current");
        current.setAccessible(true);
        previous = current.get(null);
        MethodHandle host = MethodHandles.lookup().findStatic(DataComponentTest.class, "host",
                MethodType.methodType(int.class, int.class, int.class, MemorySegment.class, int.class,
                        MemorySegment.class, int.class));
        MethodHandle[] downcalls = new MethodHandle[NativeTable.Slot.values().length];
        downcalls[NativeTable.Slot.HOST_CALL.index()] = host;
        Constructor<?> make = null;
        for (Constructor<?> c : NativeTable.class.getDeclaredConstructors()) {
            if (c.getParameterCount() == 4) {
                make = c;
            }
        }
        make.setAccessible(true);
        current.set(null, make.newInstance(MemorySegment.NULL, 5, downcalls, null));
    }

    @AfterAll
    static void restore() throws Exception {
        current.set(null, previous);
    }

    // A host that knows nothing.
    static int host(int op, int world, MemorySegment in, int length, MemorySegment out, int capacity) {
        return -1;
    }

    // Writes a value.
    @SuppressWarnings("unchecked")
    private static <T> T roundTrip(DataComponentType.Valued<T> type, T value) {
        ComponentType.WithValue<T> valued = (ComponentType.WithValue<T>) ComponentRegistry.get()
                .byName(type.getKey().toString());
        assertNotNull(valued, type.toString());
        Object nbt = Nbt.decode(Nbt.encode(valued.write(value)));
        T back = valued.read(nbt);
        assertEquals(value, back, type.toString());
        return back;
    }

    @SuppressWarnings("unchecked")
    private static <T> ComponentType.WithValue<T> adapter(DataComponentType.Valued<T> type) {
        return (ComponentType.WithValue<T>) ComponentRegistry.get().byName(type.getKey().toString());
    }

    private static <T> Object saved(DataComponentType.Valued<T> type, T value) {
        return adapter(type).write(value);
    }

    @Test
    void typesResolveWithTheirPaperShape() {
        assertInstanceOf(DataComponentType.Valued.class, DataComponentTypes.FOOD);
        assertInstanceOf(DataComponentType.NonValued.class, DataComponentTypes.UNBREAKABLE);
        assertInstanceOf(DataComponentType.NonValued.class, DataComponentTypes.GLIDER);
        assertEquals(NamespacedKey.minecraft("villager/variant"), DataComponentTypes.VILLAGER_VARIANT.getKey());
        assertSame(DataComponentTypes.LORE, Registry.DATA_COMPONENT_TYPE.get(NamespacedKey.minecraft("lore")));
        assertTrue(DataComponentTypes.MAX_STACK_SIZE.isPersistent());
        assertFalse(DataComponentTypes.MAP_POST_PROCESSING.isPersistent());
        assertTrue(Registry.DATA_COMPONENT_TYPE.size() >= 100);
    }

    @Test
    void dispenseBehaviorStaysAnUntouchedNamedType() {
        // Paper gives it no value.
        ComponentType type = ComponentType.of(NamespacedKey.minecraft("dispense_behavior"), true);
        assertInstanceOf(ComponentType.Other.class, type);
        assertEquals("minecraft:dispense_behavior", type.name());
        assertEquals(type.getKey(), DataComponentTypeKeys.DISPENSE_BEHAVIOR.key());
    }

    @Test
    void loreStylesLinesLikeVanilla() {
        ItemLore lore = ItemLore.lore(List.of(Component.text("plain"),
                Component.text("red", NamedTextColor.RED).decoration(TextDecoration.ITALIC, false),
                Component.text("a").append(Component.text("b", NamedTextColor.BLUE)).append(Component.text("c"))));
        List<Component> styled = lore.styledLines();
        assertEquals(NamedTextColor.DARK_PURPLE, styled.get(0).color());
        assertEquals(TextDecoration.State.TRUE, styled.get(0).decoration(TextDecoration.ITALIC));
        assertEquals(NamedTextColor.RED, styled.get(1).color());
        assertEquals(TextDecoration.State.FALSE, styled.get(1).decoration(TextDecoration.ITALIC));
        assertEquals(lore, roundTrip(DataComponentTypes.LORE, lore));
    }

    @Test
    void simpleValuesKeepTheirSavedForm() {
        assertEquals(16, saved(DataComponentTypes.MAX_STACK_SIZE, 16));
        assertEquals("epic", saved(DataComponentTypes.RARITY, ItemRarity.EPIC));
        assertEquals("light_blue", saved(DataComponentTypes.BASE_COLOR, DyeColor.LIGHT_BLUE));
        assertEquals("snow", saved(DataComponentTypes.FOX_VARIANT, Fox.Type.SNOW));
        assertEquals("evil", saved(DataComponentTypes.RABBIT_VARIANT, Rabbit.Type.THE_KILLER_BUNNY));
        assertEquals((byte) 1, saved(DataComponentTypes.ENCHANTMENT_GLINT_OVERRIDE, true));
        roundTrip(DataComponentTypes.ITEM_MODEL, Key.key("magnetite", "ruby"));
        roundTrip(DataComponentTypes.CUSTOM_NAME, Component.text("Edge", NamedTextColor.GOLD));
        roundTrip(DataComponentTypes.RECIPES, List.of(Key.key("minecraft:stick")));
    }

    @Test
    void consumablesAndFoodFollowTheCodecFields() {
        FoodProperties food = FoodProperties.food().nutrition(7).saturation(3.5F).canAlwaysEat(true).build();
        @SuppressWarnings("unchecked")
        Map<String, Object> nbt = (Map<String, Object>) saved(DataComponentTypes.FOOD, food);
        assertEquals(7, nbt.get("nutrition"));
        assertEquals(3.5F, nbt.get("saturation"));
        roundTrip(DataComponentTypes.FOOD, food);
        assertEquals(food, food.toBuilder().build());
        Consumable consumable = Consumable.consumable().consumeSeconds(0.8F).animation(ItemUseAnimation.DRINK)
                .sound(Sound.ENTITY_GENERIC_DRINK).hasConsumeParticles(false)
                .addEffect(ConsumeEffect.clearAllStatusEffects())
                .addEffect(ConsumeEffect.teleportRandomlyEffect(8))
                .addEffect(ConsumeEffect.playSoundConsumeEffect(Sound.BLOCK_BELL_USE))
                .addEffect(ConsumeEffect.applyStatusEffects(List.of(new PotionEffect(PotionEffectType.SPEED, 100, 1)), 0.5F))
                .build();
        roundTrip(DataComponentTypes.CONSUMABLE, consumable);
        assertThrows(IllegalArgumentException.class, () -> ConsumeEffect.applyStatusEffects(List.of(), 2));
        UseCooldown cooldown = UseCooldown.useCooldown(2).cooldownGroup(Key.key("magnetite:wands")).build();
        roundTrip(DataComponentTypes.USE_COOLDOWN, cooldown);
    }

    @Test
    void toolsWeaponsAndArmorRoundTrip() {
        Tool tool = Tool.tool().defaultMiningSpeed(2).damagePerBlock(3).canDestroyBlocksInCreative(false)
                .addRule(Tool.rule(RegistrySet.keySet(RegistryKey.BLOCK,
                        TypedKey.create(RegistryKey.BLOCK, Key.key("minecraft:stone"))), 8F, TriState.TRUE))
                .build();
        Tool back = roundTrip(DataComponentTypes.TOOL, tool);
        assertEquals(TriState.TRUE, back.rules().getFirst().correctForDrops());
        // A tag keeps its key across the saved form.
        Object tagged = Map.of("rules", List.of(Map.of("blocks", "#minecraft:mineable/pickaxe")));
        ComponentType.WithValue<?> toolType = (ComponentType.WithValue<?>) ComponentRegistry.get()
                .byName("minecraft:tool");
        assertNotNull(toolType);
        Tool fromTag = (Tool) toolType.read(tagged);
        assertNotNull(fromTag);
        assertInstanceOf(Tag.class, fromTag.rules().getFirst().blocks());
        Equippable equippable = Equippable.equippable(EquipmentSlot.HEAD).assetId(Key.key("minecraft:diamond"))
                .cameraOverlay(Key.key("misc/pumpkinblur")).swappable(false).equipOnInteract(true).build();
        roundTrip(DataComponentTypes.EQUIPPABLE, equippable);
        assertEquals(equippable, equippable.toBuilder().build());
        AttackRange range = AttackRange.attackRange().maxReach(6).hitboxMargin(0.1F).build();
        roundTrip(DataComponentTypes.ATTACK_RANGE, range);
        KineticWeapon kinetic = KineticWeapon.kineticWeapon().delayTicks(4)
                .damageConditions(KineticWeapon.condition(20, 1.5F, 0)).hitSound(Sound.ITEM_SPEAR_HIT).build();
        roundTrip(DataComponentTypes.KINETIC_WEAPON, kinetic);
        BlocksAttacks shield = BlocksAttacks.blocksAttacks().blockDelaySeconds(0.25F)
                .addDamageReduction(DamageReduction.damageReduction().base(1).factor(0.5F).build())
                .itemDamage(ItemDamageFunction.itemDamageFunction().threshold(3).base(1).factor(1).build())
                .blockSound(Sound.ITEM_SHIELD_BLOCK).build();
        roundTrip(DataComponentTypes.BLOCKS_ATTACKS, shield);
        assertEquals(0, shield.itemDamage().damageToApply(2));
        assertEquals(5, shield.itemDamage().damageToApply(4.5F));
    }

    @Test
    @SuppressWarnings("deprecation")
    void modifiersEnchantmentsAndPotionsRoundTrip() {
        Attribute armor = Registry.ATTRIBUTE.get(NamespacedKey.minecraft("armor"));
        assertNotNull(armor);
        AttributeModifier mod = new AttributeModifier(new NamespacedKey("magnetite", "plate"), 4,
                AttributeModifier.Operation.ADD_NUMBER, EquipmentSlotGroup.CHEST);
        ItemAttributeModifiers modifiers = ItemAttributeModifiers.itemAttributes()
                .addModifier(armor, mod, AttributeModifierDisplay.hidden()).build();
        ItemAttributeModifiers back = roundTrip(DataComponentTypes.ATTRIBUTE_MODIFIERS, modifiers);
        assertEquals(EquipmentSlotGroup.CHEST, back.modifiers().getFirst().getGroup());
        assertInstanceOf(AttributeModifierDisplay.Hidden.class, back.modifiers().getFirst().display());
        ItemEnchantments enchants = ItemEnchantments.itemEnchantments()
                .add(Registry.ENCHANTMENT.getOrThrow(NamespacedKey.minecraft("sharpness")), 5).build();
        roundTrip(DataComponentTypes.ENCHANTMENTS, enchants);
        assertThrows(IllegalArgumentException.class, () -> ItemEnchantments.itemEnchantments()
                .add(Registry.ENCHANTMENT.getOrThrow(NamespacedKey.minecraft("sharpness")), 0));
        PotionContents potion = PotionContents.potionContents().potion(PotionType.SWIFTNESS)
                .customColor(Color.fromARGB(0xFF112233)).customName("magic")
                .addCustomEffect(new PotionEffect(PotionEffectType.LUCK, 200, 0)).build();
        roundTrip(DataComponentTypes.POTION_CONTENTS, potion);
        assertEquals(Color.fromARGB(0xFF112233), potion.computeEffectiveColor());
        CustomModelData model = CustomModelData.customModelData().addFloat(2.5F).addFlag(true).addString("ruby")
                .addColor(Color.fromRGB(0x00FF00)).build();
        roundTrip(DataComponentTypes.CUSTOM_MODEL_DATA, model);
    }

    @Test
    void booksProfilesSignsAndTooltipsRoundTrip() {
        WritableBookContent writable = WritableBookContent.writeableBookContent().addPage("one")
                .addFilteredPage(Filtered.of("two", "t*o")).build();
        roundTrip(DataComponentTypes.WRITABLE_BOOK_CONTENT, writable);
        WrittenBookContent written = WrittenBookContent.writtenBookContent("Tales", "Steve").generation(1)
                .addPage(Component.text("Once")).resolved(true).build();
        roundTrip(DataComponentTypes.WRITTEN_BOOK_CONTENT, written);
        assertThrows(IllegalArgumentException.class,
                () -> WrittenBookContent.writtenBookContent("x".repeat(33), "Steve"));
        UUID id = UUID.fromString("11111111-2222-3333-4444-555555555555");
        ResolvableProfile profile = ResolvableProfile.resolvableProfile().name("Notch").uuid(id)
                .addProperty(new ProfileProperty("textures", "abc", "sig"))
                .skinPatch(p -> p.model(PlayerTextures.SkinModel.SLIM)).build();
        roundTrip(DataComponentTypes.PROFILE, profile);
        assertFalse(profile.dynamic());
        assertTrue(ResolvableProfile.resolvableProfile().name("jeb_").build().dynamic());
        SignText sign = SignText.signText().line(1, Component.text("hi")).color(DyeColor.RED).hasGlowingText(true)
                .build();
        roundTrip(DataComponentTypes.SIGN_TEXT_FRONT, sign);
        TooltipDisplay tooltip = TooltipDisplay.tooltipDisplay().hideTooltip(false)
                .addHiddenComponents(DataComponentTypes.ENCHANTMENTS, DataComponentTypes.DAMAGE).build();
        roundTrip(DataComponentTypes.TOOLTIP_DISPLAY, tooltip);
        ItemAdventurePredicate canBreak = ItemAdventurePredicate.itemAdventurePredicate()
                .addPredicate(BlockPredicate.predicate().blocks(RegistrySet.keySet(RegistryKey.BLOCK,
                        TypedKey.create(RegistryKey.BLOCK, Key.key("minecraft:dirt"))))
                        .build())
                .build();
        roundTrip(DataComponentTypes.CAN_BREAK, canBreak);
    }

    @Test
    void mapDecorationsKeepTheirEntries() {
        MapCursor.Type type = Registry.MAP_DECORATION_TYPE.get(NamespacedKey.minecraft("target_x"));
        assertNotNull(type);
        MapDecorations decorations = MapDecorations.mapDecorations(Map.of("x",
                MapDecorations.decorationEntry(type, 10, -4, 180)));
        MapDecorations back = roundTrip(DataComponentTypes.MAP_DECORATIONS, decorations);
        assertNotNull(back.decoration("x"));
        assertNull(back.decoration("y"));
    }

    @Test
    @SuppressWarnings({"deprecation", "removal"})
    void entriesMadeInPlaceStayOnItems() {
        TrimMaterial material = TrimMaterial.create(b -> b.empty().paletteId(Key.key("shop:copper"))
                .description(Component.translatable("shop.copper", NamedTextColor.GOLD)));
        TrimPattern pattern = TrimPattern.create(b -> b.empty().assetId(Key.key("shop:waves"))
                .description(Component.text("Waves")));
        assertEquals("shop.copper", material.getTranslationKey());
        assertThrows(UnsupportedOperationException.class, pattern::getTranslationKey);
        assertThrows(IllegalStateException.class, material::getKey);
        ItemArmorTrim trim = ItemArmorTrim.itemArmorTrim(new ArmorTrim(material, pattern)).build();
        ArmorTrim back = adapter(DataComponentTypes.TRIM).read(
                Nbt.decode(Nbt.encode(saved(DataComponentTypes.TRIM, trim)))).armorTrim();
        assertEquals(material, back.getMaterial());
        assertEquals(pattern, back.getPattern());
        assertEquals(Component.text("Waves"), back.getPattern().description());
        assertEquals(Map.of("asset_id", "shop:waves", "description", "Waves", "decal", false),
                ((Map<?, ?>) saved(DataComponentTypes.TRIM, trim)).get("pattern"));

        MusicInstrument horn = MusicInstrument.create(b -> b.empty().duration(7).range(32.5f)
                .soundEvent(sound -> sound.empty().location(Key.key("shop:horn")))
                .description(Component.text("Horn")));
        MusicInstrument same = roundTrip(DataComponentTypes.INSTRUMENT, horn);
        assertEquals(7f, same.getDuration());
        assertEquals(32.5f, same.getRange());
        assertEquals(Key.key("shop:horn"), same.getSound().location());
        assertThrows(IllegalStateException.class, () -> MusicInstrument.create(b -> b.empty().range(3)));
        assertThrows(IllegalStateException.class, () -> TrimPattern.create(b -> { }));
    }
}
