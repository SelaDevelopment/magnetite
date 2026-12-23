package dev.magnetite.bridge.plugin;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.bridge.world.LegacyData;
import java.io.IOException;
import java.io.InputStream;
import java.lang.classfile.ClassFile;
import java.lang.classfile.CodeBuilder;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Set;
import java.util.function.BiConsumer;
import java.util.function.Consumer;
import java.util.function.Function;
import java.util.function.Supplier;
import org.bukkit.Bukkit;
import org.bukkit.ChunkSnapshot;
import org.bukkit.Material;
import org.bukkit.block.Block;
import org.bukkit.block.BlockState;
import org.bukkit.entity.HumanEntity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.RecipeChoice;
import org.bukkit.inventory.ShapedRecipe;
import org.bukkit.material.MaterialData;

/** Runs classes of a plugin without an api-version. */
@SuppressWarnings({"deprecation", "removal"})
public final class OldPluginHarness {

    private static final ClassDesc MATERIAL = ClassDesc.of("org.bukkit.Material");
    private static final ClassDesc BLOCK = ClassDesc.of("org.bukkit.block.Block");
    private static final ClassDesc STACK = ClassDesc.of("org.bukkit.inventory.ItemStack");
    private static final ClassDesc SNAPSHOT = ClassDesc.of("org.bukkit.ChunkSnapshot");

    private OldPluginHarness() {
    }

    /** The code of a plugin that gets numbered materials. */
    public static final class OldPlugin {

        private OldPlugin() {
        }

        /** Tells about the materials the plugin sees. */
        public static List<Object> materials() {
            return List.of(Material.STONE.name(), Material.STONE.toString(), Material.valueOf("WOOL").name(),
                    Material.matchMaterial("wool").getId(), Material.matchMaterial("35").name(),
                    Material.values()[Material.DIRT.ordinal()].name(), Material.values().length,
                    Enum.valueOf(Material.class, "WOOL").name());
        }

        /** Places a block and reads it in several ways. */
        public static List<Object> blocks(Block block) {
            List<Object> seen = new ArrayList<>();
            block.setType(Material.JUKEBOX);
            seen.add(block.getType().name());
            seen.add(block.getType() == Material.JUKEBOX);
            seen.add(switch (block.getType()) {
                case STONE -> "stone";
                case JUKEBOX -> "jukebox";
                default -> "other";
            });
            Function<Block, Material> type = Block::getType;
            Supplier<Material> again = block::getType;
            BiConsumer<Block, Material> place = Block::setType;
            seen.add(type.apply(block).name() + again.get().getId());
            place.accept(block, Material.DIRT);
            seen.add(block.getType().getId());
            BlockState state = block.getState();
            state.setType(Material.STONE);
            seen.add(state.getType().getId());
            seen.add(state.getData().getItemType().name());
            seen.add(block.getWorld().getType(block.getLocation()).name());
            return seen;
        }

        /** Makes items and reads them. */
        public static List<Object> items(Inventory chest) {
            ItemStack red = new ItemStack(Material.valueOf("WOOL"), 3, (short) 14);
            List<Object> seen = new ArrayList<>();
            seen.add(red.getType().name());
            seen.add(red.getDurability());
            seen.add(red.getData().getData());
            red.setDurability((short) 0);
            seen.add(red.getDurability());
            red.setDurability((short) 14);
            chest.setItem(4, red);
            seen.add(chest.contains(Material.valueOf("WOOL")));
            seen.add(chest.first(Material.valueOf("WOOL")));
            seen.add(chest.contains(Material.valueOf("WOOL"), 4));
            seen.add(chest.contains(Material.STONE));
            ItemStack sword = new ItemStack(Material.DIAMOND_SWORD);
            sword.setDurability((short) 7);
            seen.add(sword.getDurability());
            Function<ItemStack, Material> type = ItemStack::getType;
            seen.add(type.apply(sword).getId());
            return seen;
        }

        /** Passes a material before other arguments of several sizes. */
        public static void cooldown(HumanEntity human) {
            human.setCooldown(Material.valueOf("WOOL"), 20);
        }

        /** Looks through some blocks. */
        public static void sight(LivingEntity human) {
            human.getTargetBlock(Set.of(Material.valueOf("WOOL")), 5);
        }

        /** Takes wool of one or of every color. */
        public static ShapedRecipe recipe(ShapedRecipe recipe) {
            return recipe.shape("ab").setIngredient('a', Material.valueOf("WOOL"), 14)
                    .setIngredient('b', new MaterialData(Material.valueOf("WOOL"), (byte) -1));
        }
    }

    private static final class Loader extends ClassLoader {
        private final ApiRewriter rewriter = new ApiRewriter(OldPluginHarness.class.getClassLoader(),
                PluginAge.of(null));

        Loader() {
            super(OldPluginHarness.class.getClassLoader());
        }

        Class<?> define(byte[] bytes) {
            byte[] now = rewriter.rewrite(bytes, this);
            return defineClass(null, now, 0, now.length);
        }

        @Override
        protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
            Class<?> known = findLoadedClass(name);
            if (known != null || !name.startsWith(OldPluginHarness.class.getName() + "$")) {
                return known != null ? known : super.loadClass(name, resolve);
            }
            try (InputStream in = getParent().getResourceAsStream(name.replace('.', '/') + ".class")) {
                return define(in.readAllBytes());
            } catch (IOException e) {
                throw new ClassNotFoundException(name, e);
            }
        }
    }

    private static Object call(String name, Class<?> takes, Object with) throws ReflectiveOperationException {
        Class<?> plugin = new Loader().loadClass(OldPlugin.class.getName());
        return plugin.getMethod(name, takes).invoke(null, with);
    }

    /** Runs the checks. */
    public static void run() throws ReflectiveOperationException {
        materialsHaveTheirOldNames();
        blocksAreNumbered();
        itemsKeepTheirDataValue();
        callsGetTheCurrentMaterials();
        recipesReadTheDataValue();
        callsWithNumbersWork();
        lateClassesStayCurrent();
    }

    private static void materialsHaveTheirOldNames() throws ReflectiveOperationException {
        long numbered = Arrays.stream(Material.values()).filter(Material::isLegacy).count();
        Class<?> plugin = new Loader().loadClass(OldPlugin.class.getName());
        assertEquals(List.of("STONE", "STONE", "WOOL", 35, "WOOL", "DIRT", (int) numbered, "WOOL"),
                plugin.getMethod("materials").invoke(null));
    }

    private static Block block() {
        return Bukkit.getWorlds().getFirst().getBlockAt(41, 90, 41);
    }

    private static void blocksAreNumbered() throws ReflectiveOperationException {
        Block block = block();
        assertEquals(List.of("JUKEBOX", true, "jukebox", "JUKEBOX84", 3, 1, "STONE", "DIRT"),
                call("blocks", Block.class, block));
        assertSame(Material.DIRT, block.getType());
        block.setType(Material.AIR);
    }

    private static void itemsKeepTheirDataValue() throws ReflectiveOperationException {
        Inventory chest = Bukkit.createInventory(null, 9);
        assertEquals(List.of("WOOL", (short) 14, (byte) 14, (short) 0, true, 4, false, false, (short) 7, 276),
                call("items", Inventory.class, chest));
        assertSame(Material.RED_WOOL, chest.getItem(4).getType());
    }

    private static List<Object> asked(String name, Class<?> type) throws ReflectiveOperationException {
        List<Object> seen = new ArrayList<>();
        InvocationHandler record = (self, method, args) -> {
            seen.addAll(Arrays.asList(args));
            return null;
        };
        call(name, type, Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[] {type}, record));
        return seen;
    }

    private static void callsGetTheCurrentMaterials() throws ReflectiveOperationException {
        assertEquals(List.of(Material.WHITE_WOOL, 20), asked("cooldown", HumanEntity.class));
        assertEquals(List.of(LegacyData.family(Material.LEGACY_WOOL), 5), asked("sight", LivingEntity.class));
        assertEquals(Set.of(Material.WHITE_WOOL, Material.RED_WOOL), LegacyData.family(Material.LEGACY_WOOL));
    }

    private static void recipesReadTheDataValue() throws ReflectiveOperationException {
        ShapedRecipe recipe = (ShapedRecipe) call("recipe", ShapedRecipe.class,
                new ShapedRecipe(new ItemStack(Material.STONE)));
        assertEquals(new RecipeChoice.MaterialChoice(Material.RED_WOOL), recipe.getChoiceMap().get('a'));
        assertEquals(Set.of(Material.WHITE_WOOL, Material.RED_WOOL),
                Set.copyOf(((RecipeChoice.MaterialChoice) recipe.getChoiceMap().get('b')).getChoices()));
    }

    // Calls the plugin API lost.
    private static Object old(ClassDesc gives, Class<?> takes, Object with, Consumer<CodeBuilder> code)
            throws ReflectiveOperationException {
        ClassDesc type = ClassDesc.of(OldPluginHarness.class.getName() + "Calls");
        byte[] bytes = ClassFile.of().build(type, file -> file.withFlags(ClassFile.ACC_PUBLIC).withMethodBody("run",
                MethodTypeDesc.of(gives, takes.describeConstable().orElseThrow()),
                ClassFile.ACC_PUBLIC | ClassFile.ACC_STATIC, code));
        try {
            return new Loader().define(bytes).getMethod("run", takes).invoke(null, with);
        } catch (InvocationTargetException e) {
            throw new AssertionError(e.getCause());
        }
    }

    private static void callsWithNumbersWork() throws ReflectiveOperationException {
        Block block = block();
        MethodTypeDesc place = MethodTypeDesc.of(ConstantDescs.CD_boolean, ConstantDescs.CD_int, ConstantDescs.CD_byte,
                ConstantDescs.CD_boolean);
        MethodTypeDesc number = MethodTypeDesc.of(ConstantDescs.CD_int);
        assertEquals(true, old(ConstantDescs.CD_boolean, Block.class, block, code -> code.aload(0).bipush(84).iconst_1()
                .iconst_0().invokeinterface(BLOCK, "setTypeIdAndData", place).ireturn()));
        assertEquals("true", block.getBlockData().getAsString().replaceAll(".*has_record=(\\w+).*", "$1"));
        assertEquals(84, old(ConstantDescs.CD_int, Block.class, block,
                code -> code.aload(0).invokeinterface(BLOCK, "getTypeId", number).ireturn()));
        assertEquals((byte) 1, block.getData());
        old(ConstantDescs.CD_void, Block.class, block, code -> code.aload(0).iconst_0().invokeinterface(BLOCK, "setData",
                MethodTypeDesc.of(ConstantDescs.CD_void, ConstantDescs.CD_byte)).return_());
        assertEquals((byte) 0, block.getData());
        assertEquals(false, old(ConstantDescs.CD_boolean, Block.class, block, code -> code.aload(0).sipush(9999)
                .iconst_0().iconst_0().invokeinterface(BLOCK, "setTypeIdAndData", place).ireturn()));
        ChunkSnapshot snapshot = block.getChunk().getChunkSnapshot();
        assertEquals(84, old(ConstantDescs.CD_int, ChunkSnapshot.class, snapshot, code -> code.aload(0).bipush(9)
                .bipush(90).bipush(9).invokeinterface(SNAPSHOT, "getBlockTypeId", MethodTypeDesc.of(ConstantDescs.CD_int,
                        ConstantDescs.CD_int, ConstantDescs.CD_int, ConstantDescs.CD_int)).ireturn()));
        block.setType(Material.AIR);
        ItemStack red = (ItemStack) old(STACK, Block.class, block, code -> code.new_(STACK).dup().bipush(35).iconst_2()
                .bipush(14).invokespecial(STACK, ConstantDescs.INIT_NAME, MethodTypeDesc.of(ConstantDescs.CD_void,
                        ConstantDescs.CD_int, ConstantDescs.CD_int, ConstantDescs.CD_short)).areturn());
        assertSame(Material.RED_WOOL, red.getType());
        assertEquals(2, red.getAmount());
        assertEquals(35, old(ConstantDescs.CD_int, ItemStack.class, red,
                code -> code.aload(0).invokevirtual(STACK, "getTypeId", number).ireturn()));
        assertNull(old(MATERIAL, Block.class, block, code -> code.sipush(9999).invokestatic(MATERIAL, "getMaterial",
                MethodTypeDesc.of(MATERIAL, ConstantDescs.CD_int)).areturn()));
        assertSame(Material.LEGACY_WOOL, old(MATERIAL, Block.class, block,
                code -> code.getstatic(MATERIAL, "WOOL", MATERIAL).areturn()));
    }

    private static void lateClassesStayCurrent() throws ReflectiveOperationException {
        assertSame(Material.STONE, old(MATERIAL, Block.class, block(), code -> code
                .getstatic(MATERIAL, "RED_WOOL", MATERIAL).pop().getstatic(MATERIAL, "STONE", MATERIAL).areturn()));
        assertFalse(Material.STONE.isLegacy());
        assertTrue(Material.LEGACY_STONE.isLegacy());
    }
}
