package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.ClientOption;
import com.destroystokyo.paper.block.TargetBlockInfo;
import com.destroystokyo.paper.entity.TargetEntityInfo;
import com.destroystokyo.paper.profile.PlayerProfile;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.dialog.DialogNbt;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.ItemOps;
import dev.magnetite.bridge.inventory.MagnetiteInventoryView;
import dev.magnetite.bridge.map.MagnetiteMapView;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.registry.GameData;
import dev.magnetite.bridge.server.Text;
import dev.magnetite.bridge.world.StateBlockData;
import dev.magnetite.bridge.world.TileSnapshot;
import io.papermc.paper.ban.BanListType;
import io.papermc.paper.datacomponent.DataComponentTypes;
import io.papermc.paper.datacomponent.item.WrittenBookContent;
import io.papermc.paper.dialog.Dialog;
import io.papermc.paper.entity.PlayerGiveResult;
import io.papermc.paper.math.Position;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Date;
import java.util.LinkedList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ThreadLocalRandom;
import java.util.function.Consumer;
import java.util.logging.Level;
import net.kyori.adventure.chat.SignedMessage;
import net.kyori.adventure.dialog.DialogLike;
import net.kyori.adventure.inventory.Book;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import org.bukkit.Axis;
import org.bukkit.BanEntry;
import org.bukkit.Bukkit;
import org.bukkit.Color;
import org.bukkit.DyeColor;
import org.bukkit.Effect;
import org.bukkit.EntityEffect;
import org.bukkit.Instrument;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.Note;
import org.bukkit.Sound;
import org.bukkit.SoundCategory;
import org.bukkit.Statistic;
import org.bukkit.Tag;
import org.bukkit.WeatherType;
import org.bukkit.World;
import org.bukkit.ban.IpBanList;
import org.bukkit.ban.ProfileBanList;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.Sign;
import org.bukkit.block.TileState;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.sign.Side;
import org.bukkit.conversations.Conversation;
import org.bukkit.conversations.ConversationAbandonedEvent;
import org.bukkit.conversations.ManuallyAbandonedConversationCanceller;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.entity.EnderPearl;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Firework;
import org.bukkit.entity.FishHook;
import org.bukkit.entity.Item;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.entity.Projectile;
import org.bukkit.entity.memory.MemoryKey;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.MainHand;
import org.bukkit.inventory.Merchant;
import org.bukkit.inventory.MerchantRecipe;
import org.bukkit.inventory.PlayerInventory;
import org.bukkit.inventory.meta.Damageable;
import org.bukkit.map.MapView;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.util.RayTraceResult;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Client packets, menus, statistics, bans, conversations and plugin time and weather. */
@SuppressWarnings({"deprecation", "removal"})
public abstract class PlayerApi extends PlayerBase {

    private static final int MENU_STATION = 3;
    private static final int MENU_MERCHANT = 4;
    private static final int MENU_DATA = 5;

    private final LinkedList<Conversation> conversations = new LinkedList<>();
    private final Set<UUID> unlisted = ConcurrentHashMap.newKeySet();
    private volatile long playerTime;
    private volatile boolean playerTimeRelative = true;
    private volatile boolean ownTime;
    private volatile @Nullable WeatherType playerWeather;

    /** Creates the base. */
    protected PlayerApi() {
    }

    private boolean client(int op, Wire.Writer body) {
        return isOnline() && PlayerHost.client(id(), op, body);
    }

    private static Wire.Writer pos(Wire.Writer w, Location at) {
        return w.i32(at.getBlockX()).i32(at.getBlockY()).i32(at.getBlockZ());
    }

    private static Wire.Writer dbl(Wire.Writer w, double v) {
        return w.i64(Double.doubleToLongBits(v));
    }

    // Client only packets

    @Override
    public void sendSignChange(Location loc, String @Nullable [] lines, DyeColor dyeColor, boolean hasGlowingText) {
        List<Component> parts = new ArrayList<>(4);
        for (int i = 0; i < 4; i++) {
            String line = lines != null && i < lines.length ? lines[i] : null;
            parts.add(line == null ? Component.empty() : Text.fromLegacy(line));
        }
        sendSignChange(loc, parts, dyeColor, hasGlowingText);
    }

    @Override
    public void sendSignChange(Location loc, @Nullable List<? extends Component> lines, DyeColor dyeColor,
            boolean hasGlowingText) {
        if (lines != null && lines.size() > 4) {
            throw new IllegalArgumentException("Must have at most 4 lines");
        }
        // The block entity type follows the block the client shows there.
        String kind = Tag.ALL_HANGING_SIGNS.isTagged(loc.getBlock().getType())
                ? "minecraft:hanging_sign" : "minecraft:sign";
        Wire.Writer w = pos(new Wire.Writer(), loc).text(kind);
        for (int i = 0; i < 4; i++) {
            Component line = lines != null && i < lines.size() ? lines.get(i) : null;
            w.text(line == null ? "" : Text.toJson(line));
        }
        client(PlayerHost.C_SIGN, w.text(dyeColor.name().toLowerCase(Locale.ROOT))
                .i32(hasGlowingText ? 1 : 0));
    }

    @Override
    public void sendBlockDamage(Location loc, float progress, int sourceId) {
        if (progress < 0 || progress > 1) {
            throw new IllegalArgumentException("progress must be between 0.0 and 1.0 (inclusive)");
        }
        // Ten stages and nought clears the cracks.
        int stage = progress == 0 ? -1 : (int) (9 * progress);
        client(PlayerHost.C_BLOCK_DAMAGE, pos(new Wire.Writer().i32(sourceId), loc).i32(stage));
    }

    @Override
    public void sendBlockDamage(Location loc, float progress, Entity source) {
        sendBlockDamage(loc, progress, source.getEntityId());
    }

    @Override
    public void sendBlockUpdate(Location loc, TileState tileState) {
        Objects.requireNonNull(loc, "Location can not be null");
        Objects.requireNonNull(tileState, "TileState can not be null");
        // The update tag of the snapshot the plugin holds, changes included.
        TileSnapshot snapshot = TileSnapshot.of(tileState);
        if (snapshot == null) {
            return;
        }
        client(PlayerHost.C_BLOCK_ENTITY, pos(new Wire.Writer(), loc).text(snapshot.kind()).bytes(snapshot.nbt())
                .i32(snapshot.state()));
    }

    private static int equipmentSlot(EquipmentSlot slot) {
        // The equipment slot ids of the set equipment packet.
        return switch (slot) {
            case HAND -> 0;
            case OFF_HAND -> 1;
            case FEET -> 2;
            case LEGS -> 3;
            case CHEST -> 4;
            case HEAD -> 5;
            case BODY -> 6;
            case SADDLE -> 7;
        };
    }

    @Override
    public void sendEquipmentChange(LivingEntity entity, EquipmentSlot slot, @Nullable ItemStack item) {
        sendEquipmentChange(entity, Map.of(slot, item == null ? ItemStack.empty() : item));
    }

    @Override
    public void sendEquipmentChange(LivingEntity entity, Map<EquipmentSlot, ItemStack> items) {
        Wire.Writer w = new Wire.Writer().i32(entity.getEntityId()).i32(items.size());
        for (Map.Entry<EquipmentSlot, ItemStack> e : items.entrySet()) {
            w.i32(equipmentSlot(e.getKey())).bytes(ItemCodec.encode(e.getValue()));
        }
        client(PlayerHost.C_EQUIPMENT, w);
    }

    @Override
    public void sendEntityEffect(EntityEffect effect, Entity target) {
        if (!effect.isApplicableTo(target)) {
            throw new IllegalArgumentException(effect + " cannot be applied to " + target.getType());
        }
        client(PlayerHost.C_ENTITY_EVENT, new Wire.Writer().i32(target.getEntityId()).i32(effect.getData()));
    }

    @Override
    public void sendHurtAnimation(float yaw) {
        // The plugin yaw is relative to the player, the packet adds ninety.
        client(PlayerHost.C_HURT, dbl(new Wire.Writer().i32(id()), yaw - 90));
    }

    @Override
    public void sendExperienceChange(float progress) {
        sendExperienceChange(progress, getLevel());
    }

    @Override
    public void sendExperienceChange(float progress, int level) {
        if (progress < 0 || progress > 1) {
            throw new IllegalArgumentException("Experience progress must be between 0.0 and 1.0");
        }
        if (level < 0) {
            throw new IllegalArgumentException("Experience level must not be negative");
        }
        client(PlayerHost.C_EXPERIENCE, dbl(new Wire.Writer(), progress).i32(level).i32(getTotalExperience()));
    }

    @Override
    public void sendHealthUpdate() {
        double health = getHealth();
        if (isHealthScaled()) {
            health = health * getHealthScale() / getMaxHealth();
        }
        sendHealthUpdate(health, getFoodLevel(), getSaturation());
    }

    @Override
    public void sendHealthUpdate(double health, int foodLevel, float saturation) {
        client(PlayerHost.C_HEALTH, dbl(dbl(new Wire.Writer(), health).i32(foodLevel), saturation));
    }

    @Override
    public void sendPotionEffectChange(LivingEntity entity, PotionEffect effect) {
        // Flags of the update mob effect packet, ambient, visible and the icon.
        int flags = (effect.isAmbient() ? 1 : 0) | (effect.hasParticles() ? 2 : 0) | (effect.hasIcon() ? 4 : 0);
        client(PlayerHost.C_EFFECT, new Wire.Writer().i32(entity.getEntityId())
                .text(effect.getType().getKey().toString()).i32(effect.getAmplifier()).i32(effect.getDuration())
                .i32(flags));
    }

    @Override
    public void sendPotionEffectChangeRemove(LivingEntity entity, PotionEffectType type) {
        client(PlayerHost.C_EFFECT_REMOVE, new Wire.Writer().i32(entity.getEntityId()).text(type.getKey().toString()));
    }

    @Override
    public void sendOpLevel(byte level) {
        if (level < 0 || level > 4) {
            throw new IllegalArgumentException("Level must be within [0, 4]");
        }
        // Entity events 24 to 28 set the permission level the client shows.
        client(PlayerHost.C_ENTITY_EVENT, new Wire.Writer().i32(id()).i32(24 + level));
    }

    private void gameEvent(int event, float param) {
        client(PlayerHost.C_GAME_EVENT, dbl(new Wire.Writer().i32(event), param));
    }

    @Override
    public void showDemoScreen() {
        // Game event five with nought shows the demo welcome screen.
        gameEvent(5, 0);
    }

    @Override
    public void showWinScreen() {
        // The credits roll and the client asks to respawn when they end.
        setHasSeenWinScreen(true);
        if (isOnline()) {
            PlayerHost.flag(id(), PlayerHost.WON_GAME, true);
        }
        gameEvent(4, 1);
    }

    @Override
    public void showElderGuardian(boolean silent) {
        gameEvent(10, silent ? 0 : 1);
    }

    @Override
    public void playNote(Location loc, Instrument instrument, Note note) {
        Sound sound = instrument.getSound();
        if (sound != null) {
            playSound(loc, sound, SoundCategory.RECORDS, 3.0F, note.getPitch());
        }
    }

    @Override
    public void playEffect(Location loc, Effect effect, int data) {
        client(PlayerHost.C_LEVEL_EVENT, pos(new Wire.Writer().i32(effect.getId()), loc).i32(data).i32(0));
    }

    @Override
    public <T> void playEffect(Location loc, Effect effect, @Nullable T data) {
        if (effect.getData() != null && (data == null || !effect.getData().isAssignableFrom(data.getClass()))) {
            throw new IllegalArgumentException("Wrong kind of data for this effect");
        }
        playEffect(loc, effect, effectData(effect, data));
    }

    // CraftEffect getDataValue, the level event data of a typed value.
    private static int effectData(Effect effect, @Nullable Object data) {
        if (data == null) {
            return 0;
        }
        if (data instanceof Integer i) {
            return i;
        }
        if (data instanceof Color c) {
            return c.asRGB();
        }
        if (data instanceof BlockFace face) {
            return switch (face) {
                case DOWN -> 0;
                case UP -> 1;
                case NORTH -> 2;
                case SOUTH -> 3;
                case WEST -> 4;
                case EAST -> 5;
                default -> throw new IllegalArgumentException("Bad face " + face);
            };
        }
        if (data instanceof BlockData block) {
            return StateBlockData.stateOf(block);
        }
        if (data instanceof Material m) {
            return m.isBlock() && effect != Effect.RECORD_PLAY ? GameData.get().defaultState(m)
                    : GameData.get().itemId(m);
        }
        if (data instanceof Axis axis) {
            return axis.ordinal();
        }
        return 0;
    }

    @Override
    public void sendMap(MapView map) {
        if (!isOnline() || !(map instanceof MagnetiteMapView view)) {
            return;
        }
        MagnetiteMapView.Rendered r = view.render((Player) this);
        view.send(id(), r, view.scaleId(), view.isLocked());
    }

    @Override
    public void openBook(ItemStack book) {
        if (book.getType() != Material.WRITTEN_BOOK) {
            throw new IllegalArgumentException("Book must be Material.WRITTEN_BOOK");
        }
        client(PlayerHost.C_BOOK, new Wire.Writer().bytes(ItemCodec.encode(book)));
    }

    @Override
    public void openBook(Book book) {
        ItemStack item = ItemStack.of(Material.WRITTEN_BOOK);
        item.setData(DataComponentTypes.WRITTEN_BOOK_CONTENT,
                WrittenBookContent.writtenBookContent(Text.toPlain(book.title()), Text.toPlain(book.author()))
                        .addPages(book.pages())
                        .build());
        openBook(item);
    }

    @Override
    public void showDialog(DialogLike dialog) {
        if (!(dialog instanceof Dialog known)) {
            throw new IllegalArgumentException("Not a dialog of the server, " + dialog);
        }
        Object written = DialogNbt.of(known);
        Wire.Writer w = new Wire.Writer();
        client(PlayerHost.C_DIALOG, written instanceof String key
                ? w.i32(1).text(key) : w.i32(2).bytes(Nbt.encode(written)));
    }

    @Override
    public void closeDialog() {
        client(PlayerHost.C_DIALOG, new Wire.Writer().i32(0));
    }

    @Override
    public void deleteMessage(SignedMessage.Signature signature) {
        client(PlayerHost.C_DELETE_MESSAGE, new Wire.Writer().bytes(signature.bytes()));
    }

    @Override
    public void openVirtualSign(Position block, Side side) {
        client(PlayerHost.C_SIGN_EDITOR, new Wire.Writer().i32(block.blockX()).i32(block.blockY()).i32(block.blockZ())
                .i32(side == Side.FRONT ? 1 : 0));
    }

    @Override
    public void openSign(Sign sign, Side side) {
        if (!sign.isPlaced() || sign.getWorld() != getWorld()) {
            throw new IllegalArgumentException("Sign must be placed in the world of the player");
        }
        if (isOnline()) {
            PlayerHost.action(id(), PlayerHost.ACT_OPEN_SIGN, new byte[0], sign.getX(), sign.getY(), sign.getZ(),
                    side == Side.FRONT ? 1 : 0);
        }
    }

    // Tab list visibility and chat completions

    @Override
    public boolean isListed(Player other) {
        return !unlisted.contains(other.getUniqueId());
    }

    private boolean listed(Player other, boolean listed) {
        boolean changed = listed ? unlisted.remove(other.getUniqueId()) : unlisted.add(other.getUniqueId());
        if (changed) {
            UUID u = other.getUniqueId();
            client(PlayerHost.C_LISTED, new Wire.Writer().i64(u.getMostSignificantBits())
                    .i64(u.getLeastSignificantBits()).i32(listed ? 1 : 0));
        }
        return changed;
    }

    @Override
    public boolean listPlayer(Player other) {
        if (!canSee(other)) {
            throw new IllegalStateException("Player cannot see other player");
        }
        return listed(other, true);
    }

    @Override
    public boolean unlistPlayer(Player other) {
        if (other == this) {
            throw new IllegalArgumentException("Cannot hide player from themselves");
        }
        return listed(other, false);
    }

    private void completions(int action, Collection<String> entries) {
        Wire.Writer w = new Wire.Writer().i32(action).i32(entries.size());
        for (String s : entries) {
            w.text(s);
        }
        client(PlayerHost.C_COMPLETIONS, w);
    }

    @Override
    public void addAdditionalChatCompletions(Collection<String> completions) {
        completions(0, completions);
    }

    @Override
    public void addCustomChatCompletions(Collection<String> completions) {
        completions(0, completions);
    }

    @Override
    public void removeAdditionalChatCompletions(Collection<String> completions) {
        completions(1, completions);
    }

    @Override
    public void removeCustomChatCompletions(Collection<String> completions) {
        completions(1, completions);
    }

    @Override
    public void setCustomChatCompletions(Collection<String> completions) {
        completions(2, completions);
    }

    // Plugin time and weather

    @Override
    public void setPlayerTime(long time, boolean relative) {
        playerTime = time;
        playerTimeRelative = relative;
        ownTime = true;
        client(PlayerHost.C_TIME, new Wire.Writer().i32(relative ? 1 : 0).i64(time));
    }

    @Override
    public void resetPlayerTime() {
        ownTime = false;
        playerTime = 0;
        playerTimeRelative = true;
        client(PlayerHost.C_TIME, new Wire.Writer().i32(-1).i64(0));
    }

    @Override
    public long getPlayerTime() {
        long world = getWorld().getTime();
        // Relative time adds to the world clock and fixed time stands alone.
        return !ownTime ? world : playerTimeRelative ? world + playerTime : playerTime;
    }

    @Override
    public long getPlayerTimeOffset() {
        return ownTime ? playerTime : 0;
    }

    @Override
    public boolean isPlayerTimeRelative() {
        return !ownTime || playerTimeRelative;
    }

    @Override
    public void setPlayerWeather(WeatherType type) {
        playerWeather = type;
        client(PlayerHost.C_WEATHER, new Wire.Writer().i32(type == WeatherType.DOWNFALL ? 1 : 0));
    }

    @Override
    public @Nullable WeatherType getPlayerWeather() {
        return playerWeather;
    }

    @Override
    public void resetPlayerWeather() {
        playerWeather = null;
        client(PlayerHost.C_WEATHER, new Wire.Writer().i32(-1));
    }

    // Menus

    private @Nullable InventoryView station(@Nullable Location location, boolean force, int code, Material block,
            InventoryType type) {
        Location at = location == null ? getLocation() : location;
        if (!force && at.getBlock().getType() != block) {
            return null;
        }
        if (!isOnline()) {
            return null;
        }
        Wire.Writer w = new Wire.Writer().i32(code).text("");
        pos(w, at).i32(force ? 0 : 1);
        Native.playerMenu(id(), MENU_STATION, w.toBytes());
        // The menu opens on the next tick, the view shows what it will hold.
        Inventory top = Bukkit.createInventory(null, type);
        return new MagnetiteInventoryView((Player) this, top, getInventory(), type.defaultTitle());
    }

    private static boolean anvil(Material m) {
        return m == Material.ANVIL || m == Material.CHIPPED_ANVIL || m == Material.DAMAGED_ANVIL;
    }

    @Override
    public @Nullable InventoryView openWorkbench(@Nullable Location location, boolean force) {
        return station(location, force, 200, Material.CRAFTING_TABLE, InventoryType.WORKBENCH);
    }

    @Override
    public @Nullable InventoryView openAnvil(@Nullable Location location, boolean force) {
        Location at = location == null ? getLocation() : location;
        Material block = anvil(at.getBlock().getType()) ? at.getBlock().getType() : Material.ANVIL;
        return station(at, force, 201, block, InventoryType.ANVIL);
    }

    @Override
    public @Nullable InventoryView openEnchanting(@Nullable Location location, boolean force) {
        return station(location, force, 202, Material.ENCHANTING_TABLE, InventoryType.ENCHANTING);
    }

    @Override
    public @Nullable InventoryView openGrindstone(@Nullable Location location, boolean force) {
        return station(location, force, 203, Material.GRINDSTONE, InventoryType.GRINDSTONE);
    }

    @Override
    public @Nullable InventoryView openLoom(@Nullable Location location, boolean force) {
        return station(location, force, 204, Material.LOOM, InventoryType.LOOM);
    }

    @Override
    public @Nullable InventoryView openCartographyTable(@Nullable Location location, boolean force) {
        return station(location, force, 205, Material.CARTOGRAPHY_TABLE, InventoryType.CARTOGRAPHY);
    }

    @Override
    public @Nullable InventoryView openSmithingTable(@Nullable Location location, boolean force) {
        return station(location, force, 206, Material.SMITHING_TABLE, InventoryType.SMITHING);
    }

    @Override
    public @Nullable InventoryView openStonecutter(@Nullable Location location, boolean force) {
        return station(location, force, 207, Material.STONECUTTER, InventoryType.STONECUTTER);
    }

    @Override
    public @Nullable InventoryView openMerchant(Merchant merchant, boolean force) {
        if (!isOnline()) {
            return null;
        }
        if (merchant.isTrading() && !force) {
            return null;
        }
        Component title = merchant instanceof PluginMerchant pm ? pm.title() : Component.translatable("entity.minecraft.villager");
        Wire.Writer w = new Wire.Writer().text(Text.toJson(title)).i32(0).i32(0);
        List<MerchantRecipe> recipes = merchant.getRecipes();
        w.i32(recipes.size());
        for (MerchantRecipe r : recipes) {
            List<ItemStack> in = r.getIngredients();
            w.bytes(ItemCodec.encode(in.isEmpty() ? null : in.get(0)));
            w.bytes(ItemCodec.encode(in.size() < 2 ? null : in.get(1)));
            w.bytes(ItemCodec.encode(r.getResult()));
            w.i32(r.getUses()).i32(r.getMaxUses()).i32(r.getVillagerExperience()).i32(r.getSpecialPrice())
                    .i32(r.getDemand());
            w.i64(Double.doubleToLongBits(r.getPriceMultiplier()));
        }
        Native.playerMenu(id(), MENU_MERCHANT, w.toBytes());
        if (merchant instanceof PluginMerchant pm) {
            pm.trader((Player) this);
        }
        Inventory top = Bukkit.createInventory(null, InventoryType.MERCHANT);
        return new MagnetiteInventoryView((Player) this, top, getInventory(), title);
    }

    @Override
    public boolean setWindowProperty(InventoryView.Property prop, int value) {
        if (!isOnline() || getOpenInventory().getType() != prop.getType()) {
            return false;
        }
        Native.playerMenu(id(), MENU_DATA, new Wire.Writer().i32(prop.getId()).i32(value).toBytes());
        return true;
    }

    // Statistics

    private Statistics.Target target() {
        return new Statistics.Target(isOnline() ? id() : -1, getUniqueId());
    }

    @Override
    public int getStatistic(Statistic statistic) {
        return Statistics.get(target(), statistic, null, null);
    }

    @Override
    public int getStatistic(Statistic statistic, Material material) {
        return Statistics.get(target(), statistic, material, null);
    }

    @Override
    public int getStatistic(Statistic statistic, EntityType entityType) {
        return Statistics.get(target(), statistic, null, entityType);
    }

    @Override
    public void setStatistic(Statistic statistic, int newValue) {
        Statistics.set(target(), statistic, null, null, newValue);
    }

    @Override
    public void setStatistic(Statistic statistic, Material material, int newValue) {
        Statistics.set(target(), statistic, material, null, newValue);
    }

    @Override
    public void setStatistic(Statistic statistic, EntityType entityType, int newValue) {
        Statistics.set(target(), statistic, null, entityType, newValue);
    }

    @Override
    public void incrementStatistic(Statistic statistic) {
        Statistics.add(target(), statistic, null, null, 1);
    }

    @Override
    public void incrementStatistic(Statistic statistic, int amount) {
        Statistics.add(target(), statistic, null, null, amount);
    }

    @Override
    public void incrementStatistic(Statistic statistic, Material material) {
        Statistics.add(target(), statistic, material, null, 1);
    }

    @Override
    public void incrementStatistic(Statistic statistic, Material material, int amount) {
        Statistics.add(target(), statistic, material, null, amount);
    }

    @Override
    public void incrementStatistic(Statistic statistic, EntityType entityType) {
        Statistics.add(target(), statistic, null, entityType, 1);
    }

    @Override
    public void incrementStatistic(Statistic statistic, EntityType entityType, int amount) {
        Statistics.add(target(), statistic, null, entityType, amount);
    }

    @Override
    public void decrementStatistic(Statistic statistic) {
        Statistics.take(target(), statistic, null, null, 1);
    }

    @Override
    public void decrementStatistic(Statistic statistic, int amount) {
        Statistics.take(target(), statistic, null, null, amount);
    }

    @Override
    public void decrementStatistic(Statistic statistic, Material material) {
        Statistics.take(target(), statistic, material, null, 1);
    }

    @Override
    public void decrementStatistic(Statistic statistic, Material material, int amount) {
        Statistics.take(target(), statistic, material, null, amount);
    }

    @Override
    public void decrementStatistic(Statistic statistic, EntityType entityType) {
        Statistics.take(target(), statistic, null, entityType, 1);
    }

    @Override
    public void decrementStatistic(Statistic statistic, EntityType entityType, int amount) {
        Statistics.take(target(), statistic, null, entityType, amount);
    }

    // Bans

    @SuppressWarnings("unchecked")
    private <E extends BanEntry<? super PlayerProfile>> @Nullable E profileBan(
            @Nullable String reason, @Nullable Date expires, @Nullable String source, boolean kick) {
        ProfileBanList list = Bukkit.getBanList(BanListType.PROFILE);
        E entry = (E) list.addBan(getPlayerProfile(), reason, expires, source);
        if (kick) {
            kickPlayer(reason);
        }
        return entry;
    }

    @Override
    public <E extends BanEntry<? super PlayerProfile>> @Nullable E ban(
            @Nullable String reason, @Nullable Date expires, @Nullable String source) {
        return profileBan(reason, expires, source, true);
    }

    @Override
    public <E extends BanEntry<? super PlayerProfile>> @Nullable E ban(
            @Nullable String reason, @Nullable Instant expires, @Nullable String source) {
        return profileBan(reason, expires == null ? null : Date.from(expires), source, true);
    }

    @Override
    public <E extends BanEntry<? super PlayerProfile>> @Nullable E ban(
            @Nullable String reason, @Nullable Duration duration, @Nullable String source) {
        return profileBan(reason, duration == null ? null : Date.from(Instant.now().plus(duration)), source, true);
    }

    @Override
    public <E extends BanEntry<? super PlayerProfile>> @Nullable E ban(
            @Nullable String reason, @Nullable Date expires, @Nullable String source, boolean kickPlayer) {
        return profileBan(reason, expires, source, kickPlayer);
    }

    @Override
    public <E extends BanEntry<? super PlayerProfile>> @Nullable E ban(
            @Nullable String reason, @Nullable Instant expires, @Nullable String source, boolean kickPlayer) {
        return profileBan(reason, expires == null ? null : Date.from(expires), source, kickPlayer);
    }

    @Override
    public <E extends BanEntry<? super PlayerProfile>> @Nullable E ban(
            @Nullable String reason, @Nullable Duration duration, @Nullable String source, boolean kickPlayer) {
        return profileBan(reason, duration == null ? null : Date.from(Instant.now().plus(duration)), source,
                kickPlayer);
    }

    private @Nullable BanEntry<InetAddress> addressBan(@Nullable String reason, @Nullable Date expires,
            @Nullable String source, boolean kick) {
        InetSocketAddress address = getAddress();
        if (address == null || address.getAddress() == null) {
            throw new IllegalStateException("The player has no address");
        }
        IpBanList list = Bukkit.getBanList(BanListType.IP);
        BanEntry<InetAddress> entry = list.addBan(address.getAddress(), reason, expires, source);
        if (kick) {
            kickPlayer(reason);
        }
        return entry;
    }

    @Override
    public @Nullable BanEntry<InetAddress> banIp(@Nullable String reason, @Nullable Date expires,
            @Nullable String source, boolean kickPlayer) {
        return addressBan(reason, expires, source, kickPlayer);
    }

    @Override
    public @Nullable BanEntry<InetAddress> banIp(@Nullable String reason, @Nullable Instant expires,
            @Nullable String source, boolean kickPlayer) {
        return addressBan(reason, expires == null ? null : Date.from(expires), source, kickPlayer);
    }

    @Override
    public @Nullable BanEntry<InetAddress> banIp(@Nullable String reason, @Nullable Duration duration,
            @Nullable String source, boolean kickPlayer) {
        return addressBan(reason, duration == null ? null : Date.from(Instant.now().plus(duration)), source,
                kickPlayer);
    }

    // Conversations

    @Override
    public boolean isConversing() {
        synchronized (conversations) {
            return !conversations.isEmpty();
        }
    }

    /** Whether a modal conversation hides other chat from the player. */
    public boolean isConversingModaly() {
        synchronized (conversations) {
            return !conversations.isEmpty() && conversations.getFirst().isModal();
        }
    }

    @Override
    public void acceptConversationInput(String input) {
        Conversation current;
        synchronized (conversations) {
            current = conversations.isEmpty() ? null : conversations.getFirst();
        }
        if (current == null) {
            return;
        }
        try {
            current.acceptInput(input);
        } catch (Throwable t) {
            current.getContext().getPlugin().getLogger().log(Level.WARNING,
                    "Unexpected exception while handling conversation input", t);
        }
    }

    @Override
    public boolean beginConversation(Conversation conversation) {
        boolean first;
        synchronized (conversations) {
            if (conversations.contains(conversation)) {
                return true;
            }
            conversations.addLast(conversation);
            first = conversations.getFirst() == conversation;
        }
        if (first) {
            conversation.begin();
            conversation.outputNextPrompt();
        }
        return true;
    }

    @Override
    public void abandonConversation(Conversation conversation) {
        abandonConversation(conversation,
                new ConversationAbandonedEvent(conversation, new ManuallyAbandonedConversationCanceller()));
    }

    @Override
    public void abandonConversation(Conversation conversation, ConversationAbandonedEvent details) {
        Conversation next;
        boolean wasFirst;
        synchronized (conversations) {
            if (conversations.isEmpty()) {
                return;
            }
            wasFirst = conversations.getFirst() == conversation;
            conversations.remove(conversation);
            next = conversations.isEmpty() ? null : conversations.getFirst();
        }
        if (wasFirst) {
            conversation.abandon(details);
        }
        if (next != null) {
            next.outputNextPrompt();
        }
    }

    /** Abandons every conversation. */
    public void abandonAllConversations() {
        List<Conversation> all;
        synchronized (conversations) {
            all = new ArrayList<>(conversations);
            conversations.clear();
        }
        for (Conversation c : all) {
            try {
                c.abandon(new ConversationAbandonedEvent(c, new ManuallyAbandonedConversationCanceller()));
            } catch (Throwable t) {
                c.getContext().getPlugin().getLogger().log(Level.WARNING, "Abandoning a conversation failed", t);
            }
        }
    }

    // Items, drops and the main hand

    @Override
    public MainHand getMainHand() {
        return getClientOption(ClientOption.MAIN_HAND);
    }

    @Override
    public boolean dropItem(boolean dropAll) {
        ItemStack held = getInventory().getItemInMainHand();
        if (held.isEmpty()) {
            return false;
        }
        if (isOnline()) {
            PlayerHost.action(id(), PlayerHost.ACT_DROP, new byte[0], dropAll ? 1 : 0);
        }
        return true;
    }

    /** Throws a stack from the player, with the vanilla throw velocity. */
    private @Nullable Item throwStack(ItemStack stack, boolean throwRandomly,
            @Nullable Consumer<Item> operation) {
        if (stack.isEmpty()) {
            return null;
        }
        Location eye = getEyeLocation();
        Location at = eye.clone().subtract(0, 0.3, 0);
        ThreadLocalRandom rng = ThreadLocalRandom.current();
        Vector vel;
        if (throwRandomly) {
            float power = rng.nextFloat() * 0.5F;
            float angle = rng.nextFloat() * (float) (Math.PI * 2);
            vel = new Vector(-Math.sin(angle) * power, 0.2, Math.cos(angle) * power);
        } else {
            double yaw = Math.toRadians(eye.getYaw());
            double pitch = Math.toRadians(eye.getPitch());
            double sinPitch = Math.sin(pitch);
            double cosPitch = Math.cos(pitch);
            double sinYaw = Math.sin(yaw);
            double cosYaw = Math.cos(yaw);
            double spin = rng.nextFloat() * (Math.PI * 2);
            double spread = 0.02F * rng.nextFloat();
            vel = new Vector(-sinYaw * cosPitch * 0.3 + Math.cos(spin) * spread,
                    -sinPitch * 0.3 + 0.1 + (rng.nextFloat() - rng.nextFloat()) * 0.1F,
                    cosYaw * cosPitch * 0.3 + Math.sin(spin) * spread);
        }
        Item item = at.getWorld().dropItem(at, stack, spawned -> {
            spawned.setVelocity(vel);
            spawned.setPickupDelay(40);
            spawned.setThrower(getUniqueId());
            if (operation != null) {
                operation.accept(spawned);
            }
        });
        return item;
    }

    @Override
    public @Nullable Item dropItem(int slot, int amount, boolean throwRandomly,
            @Nullable Consumer<Item> entityOperation) {
        PlayerInventory inv = getInventory();
        if (slot < 0 || slot >= inv.getSize()) {
            throw new IllegalArgumentException("Slot " + slot + " is not a valid inventory slot");
        }
        ItemStack in = inv.getItem(slot);
        if (in == null || in.isEmpty() || amount <= 0) {
            return null;
        }
        int take = Math.min(amount, in.getAmount());
        ItemStack dropped = in.clone();
        dropped.setAmount(take);
        in.setAmount(in.getAmount() - take);
        inv.setItem(slot, in.getAmount() <= 0 ? null : in);
        return throwStack(dropped, throwRandomly, entityOperation);
    }

    @Override
    public @Nullable Item dropItem(EquipmentSlot slot, int amount, boolean throwRandomly,
            @Nullable Consumer<Item> entityOperation) {
        PlayerInventory inv = getInventory();
        ItemStack in = inv.getItem(slot);
        if (in.isEmpty() || amount <= 0) {
            return null;
        }
        int take = Math.min(amount, in.getAmount());
        ItemStack dropped = in.clone();
        dropped.setAmount(take);
        in.setAmount(in.getAmount() - take);
        inv.setItem(slot, in.getAmount() <= 0 ? null : in);
        return throwStack(dropped, throwRandomly, entityOperation);
    }

    @Override
    public @Nullable Item dropItem(ItemStack itemStack, boolean throwRandomly,
            @Nullable Consumer<Item> entityOperation) {
        return throwStack(itemStack.clone(), throwRandomly, entityOperation);
    }

    @Override
    public PlayerGiveResult give(Collection<ItemStack> items, boolean dropIfFull) {
        List<ItemStack> leftovers = new ArrayList<>();
        List<Item> drops = new ArrayList<>();
        for (ItemStack stack : items) {
            if (stack == null || stack.isEmpty()) {
                continue;
            }
            Map<Integer, ItemStack> rest = getInventory().addItem(stack.clone());
            for (ItemStack left : rest.values()) {
                leftovers.add(left);
                if (dropIfFull) {
                    Item dropped = throwStack(left, false, item -> item.setOwner(getUniqueId()));
                    if (dropped != null) {
                        drops.add(dropped);
                    }
                }
            }
        }
        List<ItemStack> left = List.copyOf(leftovers);
        List<Item> dropped = List.copyOf(drops);
        return new PlayerGiveResult() {
            @Override
            public Collection<ItemStack> leftovers() {
                return left;
            }

            @Override
            public Collection<Item> drops() {
                return dropped;
            }
        };
    }

    @Override
    public @Nullable Firework fireworkBoost(ItemStack fireworkItemStack) {
        if (fireworkItemStack.getType() != Material.FIREWORK_ROCKET) {
            throw new IllegalArgumentException("Item must be a firework rocket");
        }
        if (!isGliding() || !isOnline()) {
            return null;
        }
        HostCall.Result r = PlayerHost.call(PlayerHost.request(id(), PlayerHost.FIREWORK)
                .bytes(ItemCodec.encode(fireworkItemStack)));
        if (!r.ok()) {
            return null;
        }
        int rocket = r.reader().i32();
        return MagnetiteMob.byId(rocket) instanceof Firework f ? f : null;
    }

    @Override
    public Collection<EnderPearl> getEnderPearls() {
        List<EnderPearl> out = new ArrayList<>();
        for (World w : Bukkit.getWorlds()) {
            for (EnderPearl pearl : w.getEntitiesByClass(EnderPearl.class)) {
                if (pearl.getShooter() instanceof Player p && p.getUniqueId().equals(getUniqueId())) {
                    out.add(pearl);
                }
            }
        }
        return out;
    }

    @Override
    public @Nullable FishHook getFishHook() {
        for (FishHook hook : getWorld().getEntitiesByClass(FishHook.class)) {
            if (hook.getShooter() instanceof Player p && p.getUniqueId().equals(getUniqueId())) {
                return hook;
            }
        }
        return null;
    }

    @Override
    public @Nullable InetSocketAddress getHAProxyAddress() {
        // The proxy address of the PROXY header, none without the proxy protocol.
        return isOnline() ? PlayerProfiles.haproxy(id()) : null;
    }

    /** The profile with the properties clients see. */
    protected PlayerProfile liveProfile(UUID uuid, String name) {
        return isOnline() ? PlayerProfiles.live(id(), uuid, name) : MagnetitePlayerProfile.of(uuid, name);
    }

    /** Runs after the profile changed. */
    protected abstract void profileChanged();

    @Override
    public void setPlayerProfile(PlayerProfile profile) {
        Objects.requireNonNull(profile, "profile");
        // The player keeps its name and UUID while every client sees the new skin.
        if (isOnline()) {
            PlayerProfiles.set(id(), profile);
            profileChanged();
        }
    }

    @Override
    public boolean breakBlock(Block block) {
        if (block.getWorld() != getWorld()) {
            throw new IllegalArgumentException("Cannot break blocks across worlds");
        }
        if (block.getType().isAir() || !isOnline()) {
            return false;
        }
        PlayerHost.action(id(), PlayerHost.ACT_BREAK, new byte[0], block.getX(), block.getY(), block.getZ());
        return true;
    }

    @Override
    public void saveData() {
        if (isOnline()) {
            PlayerHost.action(id(), PlayerHost.ACT_SAVE, new byte[0]);
        }
    }

    @Override
    public void loadData() {
        if (isOnline()) {
            PlayerHost.action(id(), PlayerHost.ACT_LOAD, new byte[0]);
        }
    }

    // Targets

    @Override
    public Block getTargetBlock(int maxDistance, TargetBlockInfo.FluidMode fluidMode) {
        return Sight.targetBlockExact(this, maxDistance, Sight.fluid(fluidMode));
    }

    @Override
    public @Nullable BlockFace getTargetBlockFace(int maxDistance,
            TargetBlockInfo.FluidMode fluidMode) {
        return Sight.targetBlockFace(this, maxDistance, Sight.fluid(fluidMode));
    }

    @Override
    public @Nullable TargetBlockInfo getTargetBlockInfo(int maxDistance,
            TargetBlockInfo.FluidMode fluidMode) {
        return Sight.targetBlockInfo(this, maxDistance, fluidMode);
    }

    @Override
    public @Nullable RayTraceResult rayTraceEntities(int maxDistance, boolean ignoreBlocks) {
        return Sight.rayTraceEntities(this, maxDistance, ignoreBlocks);
    }

    @Override
    public @Nullable TargetEntityInfo getTargetEntityInfo(int maxDistance,
            boolean ignoreBlocks) {
        return Sight.targetEntityInfo(this, maxDistance, ignoreBlocks);
    }

    // Projectiles

    @Override
    public <T extends Projectile> T launchProjectile(Class<? extends T> projectile,
            @Nullable Vector velocity, @Nullable Consumer<? super T> function) {
        return Launcher.launch(this, projectile, velocity, function);
    }

    // Mending

    @Override
    public int applyMending(int amount) {
        EquipmentSlot[] slots = {EquipmentSlot.HAND, EquipmentSlot.OFF_HAND, EquipmentSlot.FEET,
            EquipmentSlot.LEGS, EquipmentSlot.CHEST, EquipmentSlot.HEAD};
        ThreadLocalRandom rng = ThreadLocalRandom.current();
        int left = amount;
        while (left > 0) {
            List<EquipmentSlot> worn = new ArrayList<>();
            for (EquipmentSlot slot : slots) {
                ItemStack item = getInventory().getItem(slot);
                if (!item.isEmpty() && item.containsEnchantment(Enchantment.MENDING)
                        && item.getItemMeta() instanceof Damageable d && d.getDamage() > 0) {
                    worn.add(slot);
                }
            }
            if (worn.isEmpty()) {
                return left;
            }
            EquipmentSlot slot = worn.get(rng.nextInt(worn.size()));
            ItemStack item = getInventory().getItem(slot);
            Damageable meta = (Damageable) item.getItemMeta();
            // Mending repairs two points of durability for each experience point.
            int repairable = left * 2;
            int repaired = Math.min(repairable, meta.getDamage());
            meta.setDamage(meta.getDamage() - repaired);
            item.setItemMeta(meta);
            getInventory().setItem(slot, item);
            if (repaired <= 0) {
                return left;
            }
            left = left - repaired * left / repairable;
        }
        return 0;
    }

    @Override
    public ItemStack damageItemStack(ItemStack stack, int amount) {
        return ItemOps.damage(stack, amount);
    }

    @Override
    public void resetFlyingTicks() {
        if (isOnline()) {
            PlayerHost.action(id(), PlayerHost.ACT_RESET_FLY, new byte[0]);
        }
    }

    // Locator bar icon

    private Object[] waypoint() {
        if (!isOnline()) {
            return new Object[] {-1, ""};
        }
        HostCall.Result r = PlayerHost.call(PlayerHost.request(id(), PlayerHost.WAYPOINT_GET));
        if (!r.ok()) {
            return new Object[] {-1, ""};
        }
        Wire.Reader in = r.reader();
        return new Object[] {in.i32(), in.text()};
    }

    private void waypoint(int color, String style) {
        if (isOnline()) {
            PlayerHost.call(PlayerHost.request(id(), PlayerHost.WAYPOINT_SET).i32(color).text(style));
        }
    }

    @Override
    public @Nullable Color getWaypointColor() {
        int rgb = (Integer) waypoint()[0];
        return rgb < 0 ? null : Color.fromRGB(rgb & 0xFFFFFF);
    }

    @Override
    public void setWaypointColor(@Nullable Color color) {
        waypoint(color == null ? -1 : color.asRGB(), (String) waypoint()[1]);
    }

    @Override
    public Key getWaypointStyle() {
        String style = (String) waypoint()[1];
        return Key.key(style.isEmpty() ? "minecraft:default" : style);
    }

    @Override
    public void setWaypointStyle(@Nullable Key key) {
        String style = key == null || key.asString().equals("minecraft:default") ? "" : key.asString();
        waypoint((Integer) waypoint()[0], style);
    }

    // Shoulder entities, kept as saved entity data

    private @Nullable Entity shoulder(int side) {
        if (!isOnline()) {
            return null;
        }
        HostCall.Result r = PlayerHost.call(PlayerHost.request(id(), PlayerHost.SHOULDER_GET).i32(side));
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        String kind = in.text();
        if (kind.isEmpty()) {
            return null;
        }
        // An entity made from the data that is not in the world.
        Location at = getLocation();
        return MagnetiteMob.embryo(kind, getWorld(), new double[] {at.getX(), at.getY(), at.getZ()});
    }

    private void shoulder(int side, @Nullable Entity entity) {
        if (!isOnline()) {
            return;
        }
        byte[] data = new byte[0];
        if (entity != null) {
            if (entity instanceof Player) {
                throw new IllegalArgumentException("Players cannot sit on shoulders");
            }
            HostCall.Result r = HostCall.call(HostCall.MOB_DATA, 0, new Wire.Writer().i32(entity.getEntityId()).toBytes());
            if (!r.ok()) {
                throw new IllegalArgumentException("Cannot save " + entity);
            }
            Wire.Reader in = r.reader();
            String kind = in.text();
            Map<String, Object> tag = Nbt.decodeCompound(in.bytes());
            tag.put("id", kind);
            data = Nbt.encode(tag);
        }
        PlayerHost.call(PlayerHost.request(id(), PlayerHost.SHOULDER_SET).i32(side).bytes(data));
        if (entity != null) {
            entity.remove();
        }
    }

    private @Nullable Entity release(int side) {
        if (!isOnline()) {
            return null;
        }
        HostCall.Result r = PlayerHost.call(PlayerHost.request(id(), PlayerHost.SHOULDER_RELEASE).i32(side));
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        String kind = in.text();
        if (kind.isEmpty()) {
            return null;
        }
        return MagnetiteMob.wrap(in);
    }

    @Override
    public @Nullable Entity getShoulderEntityLeft() {
        return shoulder(0);
    }

    @Override
    public void setShoulderEntityLeft(@Nullable Entity entity) {
        shoulder(0, entity);
    }

    @Override
    public @Nullable Entity getShoulderEntityRight() {
        return shoulder(1);
    }

    @Override
    public void setShoulderEntityRight(@Nullable Entity entity) {
        shoulder(1, entity);
    }

    @Override
    public @Nullable Entity releaseLeftShoulderEntity() {
        return release(0);
    }

    @Override
    public @Nullable Entity releaseRightShoulderEntity() {
        return release(1);
    }

    // Brain, lead and AI, which a player does not use

    @Override
    public <T> @Nullable T getMemory(MemoryKey<T> memoryKey) {
        // The player brain registers no memories.
        return null;
    }

    @Override
    public <T> void setMemory(MemoryKey<T> memoryKey, @Nullable T memoryValue) {
        // The player brain ignores memories it does not register.
    }

    @Override
    public boolean isLeashed() {
        return false;
    }

    @Override
    public Entity getLeashHolder() {
        throw new IllegalStateException("Entity not leashed");
    }

    @Override
    public boolean setLeashHolder(@Nullable Entity holder) {
        // Players are not leashable.
        return false;
    }

    @Override
    public boolean hasAI() {
        return false;
    }

    @Override
    public void setAI(boolean ai) {
        // Only mobs have the no AI flag.
    }
}
