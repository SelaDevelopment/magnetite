package dev.magnetite.bridge.entity;

import static dev.magnetite.bridge.entity.ThingState.SKIP;
import static dev.magnetite.bridge.entity.ThingState.check;
import static dev.magnetite.bridge.entity.ThingState.compound;
import static dev.magnetite.bridge.entity.ThingState.entity;
import static dev.magnetite.bridge.entity.ThingState.flag;
import static dev.magnetite.bridge.entity.ThingState.get;
import static dev.magnetite.bridge.entity.ThingState.idOf;
import static dev.magnetite.bridge.entity.ThingState.item;
import static dev.magnetite.bridge.entity.ThingState.num;
import static dev.magnetite.bridge.entity.ThingState.put;
import static dev.magnetite.bridge.entity.ThingState.real;
import static dev.magnetite.bridge.entity.ThingState.set;
import static dev.magnetite.bridge.entity.ThingState.text;

import com.destroystokyo.paper.loottable.LootableInventory;
import dev.magnetite.bridge.inventory.PotionLevels;
import dev.magnetite.bridge.inventory.ThingInventories;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.server.Text;
import dev.magnetite.bridge.world.LegacyData;
import dev.magnetite.bridge.world.StateBlockData;
import io.papermc.paper.entity.Leashable;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import net.kyori.adventure.sound.Sound;
import net.kyori.adventure.text.Component;
import org.bukkit.Art;
import org.bukkit.Bukkit;
import org.bukkit.Color;
import org.bukkit.DyeColor;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.OfflinePlayer;
import org.bukkit.Particle;
import org.bukkit.Registry;
import org.bukkit.Rotation;
import org.bukkit.TreeSpecies;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.AreaEffectCloud;
import org.bukkit.entity.BlockDisplay;
import org.bukkit.entity.Boat;
import org.bukkit.entity.Cushion;
import org.bukkit.entity.Display;
import org.bukkit.entity.EnderCrystal;
import org.bukkit.entity.EnderSignal;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Hanging;
import org.bukkit.entity.Interaction;
import org.bukkit.entity.ItemDisplay;
import org.bukkit.entity.ItemFrame;
import org.bukkit.entity.LeashHitch;
import org.bukkit.entity.LightningStrike;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Minecart;
import org.bukkit.entity.OminousItemSpawner;
import org.bukkit.entity.Painting;
import org.bukkit.entity.Player;
import org.bukkit.entity.TextDisplay;
import org.bukkit.entity.minecart.CommandMinecart;
import org.bukkit.entity.minecart.ExplosiveMinecart;
import org.bukkit.entity.minecart.HopperMinecart;
import org.bukkit.entity.minecart.PoweredMinecart;
import org.bukkit.entity.minecart.SpawnerMinecart;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemStack;
import org.bukkit.loot.LootTable;
import org.bukkit.material.MaterialData;
import org.bukkit.potion.PotionData;
import org.bukkit.potion.PotionType;
import org.bukkit.projectiles.ProjectileSource;
import org.bukkit.util.Transformation;
import org.bukkit.util.Vector;
import org.joml.Matrix4f;
import org.joml.Quaternionf;
import org.joml.Vector3f;
import org.jspecify.annotations.Nullable;

/** Methods of vehicles. */
@SuppressWarnings({"deprecation", "removal"})
final class ThingFixtures {

    // Text display style bits.
    private static final int SHADOW = 1;
    private static final int SEE_THROUGH = 2;
    private static final int DEFAULT_BACKGROUND = 4;
    private static final int ALIGN_LEFT = 8;
    private static final int ALIGN_RIGHT = 16;

    private ThingFixtures() {
    }

    static @Nullable Object answer(int id, Object proxy, String n, Object[] a) {
        Object arg = a.length > 0 ? a[0] : null;
        Object out = SKIP;
        if (proxy instanceof Minecart) {
            out = minecart(id, proxy, n, arg, a);
        } else if (proxy instanceof Boat) {
            out = boat(id, proxy, n, arg);
        } else if (proxy instanceof Hanging) {
            out = hanging(id, proxy, n, arg, a);
        } else if (proxy instanceof Display) {
            out = display(id, proxy, n, arg, a);
        } else if (proxy instanceof Interaction) {
            out = interaction(id, n, arg);
        } else if (proxy instanceof AreaEffectCloud) {
            out = cloud(id, n, arg, a);
        } else if (proxy instanceof EnderCrystal) {
            out = crystal(id, proxy, n, arg);
        } else if (proxy instanceof LightningStrike) {
            out = lightning(id, proxy, n, arg);
        } else if (proxy instanceof EnderSignal) {
            out = signal(id, proxy, n, arg, a);
        } else if (proxy instanceof OminousItemSpawner) {
            out = ominous(id, n, arg);
        } else if (proxy instanceof Cushion) {
            out = cushion(id, n, arg);
        }
        if (out == SKIP && proxy instanceof InventoryHolder holder && n.equals("getInventory")) {
            out = inventory(id, proxy, holder);
        }
        if (out == SKIP && n.equals("setLeashHolder") && proxy instanceof Leashable self) {
            out = leash(id, self, (Entity) arg);
        }
        if (out == SKIP && proxy instanceof LootableInventory) {
            out = lootable(id, proxy, n, arg, a);
        }
        if (out == SKIP && n.equals("soundSource")) {
            out = proxy instanceof Hanging ? Sound.Source.BLOCK
                    : proxy instanceof LightningStrike ? Sound.Source.WEATHER : Sound.Source.NEUTRAL;
        }
        return out;
    }

    private static @Nullable Object inventory(int id, Object proxy, InventoryHolder holder) {
        InventoryType type = proxy instanceof HopperMinecart ? InventoryType.HOPPER : InventoryType.CHEST;
        return ThingInventories.of(id, holder, type);
    }

    private static @Nullable Material material(Object proxy) {
        return Material.matchMaterial(((MagnetiteMob) Proxy.getInvocationHandler(proxy)).type().getKey().toString());
    }

    private static @Nullable Object minecart(int id, Object proxy, String n, @Nullable Object arg, Object[] a) {
        switch (n) {
            case "getDamage" -> {
                return real(id, "vehicle_damage", 0);
            }
            case "setDamage" -> {
                return put(id, "vehicle_damage", arg);
            }
            case "getMaxSpeed" -> {
                return real(id, "max_speed", 0.4);
            }
            case "setMaxSpeed" -> {
                // A negative speed is ignored.
                return (Double) arg >= 0 ? put(id, "max_speed", arg) : null;
            }
            case "isSlowWhenEmpty" -> {
                return flag(id, "slow_empty");
            }
            case "setSlowWhenEmpty" -> {
                return put(id, "slow_empty", arg);
            }
            case "getFlyingVelocityMod" -> {
                return ThingState.vector(text(id, "flying"));
            }
            case "setFlyingVelocityMod" -> {
                check(arg != null, "Vector cannot be null");
                return put(id, "flying", ThingState.text((Vector) arg));
            }
            case "getDerailedVelocityMod" -> {
                return ThingState.vector(text(id, "derailed"));
            }
            case "setDerailedVelocityMod" -> {
                check(arg != null, "Vector cannot be null");
                return put(id, "derailed", ThingState.text((Vector) arg));
            }
            case "setDisplayBlock" -> {
                MaterialData md = (MaterialData) arg;
                return put(id, "display_block", md == null ? 0
                        : StateBlockData.stateOf(LegacyData.blockData(md)));
            }
            case "getDisplayBlock" -> {
                BlockData d = StateBlockData.ofState((int) num(id, "display_block", 0));
                return LegacyData.materialData(d == null ? Material.AIR.createBlockData() : d);
            }
            case "setDisplayBlockData" -> {
                return put(id, "display_block", arg == null ? 0 : StateBlockData.stateOf((BlockData) arg));
            }
            case "getDisplayBlockData" -> {
                BlockData d = StateBlockData.ofState((int) num(id, "display_block", 0));
                return d == null ? Material.AIR.createBlockData() : d;
            }
            case "setDisplayBlockOffset" -> {
                return put(id, "display_offset", arg);
            }
            case "getDisplayBlockOffset" -> {
                return num(id, "display_offset", 6);
            }
            case "getMinecartMaterial" -> {
                // The command and spawner carts answer as a plain one.
                Material m = proxy instanceof CommandMinecart ? null : material(proxy);
                return m == null ? Material.MINECART : m;
            }
            default -> {
            }
        }
        if (proxy instanceof PoweredMinecart) {
            switch (n) {
                case "getFuel" -> {
                    return num(id, "fuel", 0);
                }
                case "setFuel" -> {
                    check((Integer) arg >= 0, "Fuel must not be less than 0");
                    return put(id, "fuel", arg);
                }
                case "getPushX" -> {
                    return real(id, "push_x", 0);
                }
                case "getPushZ" -> {
                    return real(id, "push_z", 0);
                }
                case "setPushX" -> {
                    return put(id, "push_x", arg);
                }
                case "setPushZ" -> {
                    return put(id, "push_z", arg);
                }
                default -> {
                }
            }
        }
        if (proxy instanceof ExplosiveMinecart) {
            switch (n) {
                case "getFuseTicks" -> {
                    return num(id, "cart_fuse", -1);
                }
                case "setFuseTicks" -> {
                    return put(id, "cart_fuse", arg);
                }
                case "getExplosionSpeedFactor" -> {
                    return (float) real(id, "speed_factor", 1);
                }
                case "setExplosionSpeedFactor" -> {
                    return put(id, "speed_factor", arg);
                }
                case "ignite" -> {
                    return put(id, "cart_prime", null);
                }
                case "isIgnited" -> {
                    return num(id, "cart_fuse", -1) > -1;
                }
                case "explode" -> {
                    if (a.length == 0) {
                        return put(id, "cart_explode", null);
                    }
                    double power = (Double) arg;
                    check(power >= 0 && power <= 5, "Explosion power must be between 0 and 5, given " + power);
                    return put(id, "cart_explode", power);
                }
                case "getYield" -> {
                    return (float) real(id, "cart_power", 4);
                }
                case "setYield" -> {
                    return put(id, "cart_power", ((Number) arg).doubleValue());
                }
                case "isIncendiary" -> {
                    return flag(id, "incendiary");
                }
                case "setIsIncendiary" -> {
                    return put(id, "incendiary", arg);
                }
                default -> {
                }
            }
        }
        if (proxy instanceof HopperMinecart) {
            switch (n) {
                case "isEnabled" -> {
                    return flag(id, "hopper_enabled");
                }
                case "setEnabled" -> {
                    return put(id, "hopper_enabled", arg);
                }
                case "getPickupCooldown", "setPickupCooldown" -> {
                    throw new UnsupportedOperationException("Hopper minecarts don't have cooldowns");
                }
                default -> {
                }
            }
        }
        if (proxy instanceof CommandMinecart) {
            Object out = command(id, proxy, n, arg, a.length == 0);
            if (out != SKIP) {
                return out;
            }
        }
        if (proxy instanceof SpawnerMinecart) {
            return ThingSpawner.answer(id, proxy, n, a);
        }
        return SKIP;
    }

    private static @Nullable Object command(int id, Object proxy, String n, @Nullable Object arg, boolean getter) {
        switch (n) {
            case "getCommand" -> {
                return compound(id, "command").get("Command") instanceof String s ? s : "";
            }
            case "setCommand" -> {
                Map<String, Object> c = compound(id, "command");
                c.put("Command", arg == null ? "" : arg);
                return put(id, "command", Nbt.encode(c));
            }
            case "getSuccessCount" -> {
                return compound(id, "command").get("SuccessCount") instanceof Number v ? v.intValue() : 0;
            }
            case "setSuccessCount" -> {
                Map<String, Object> c = compound(id, "command");
                c.put("SuccessCount", arg);
                return put(id, "command", Nbt.encode(c));
            }
            case "lastOutput" -> {
                if (getter) {
                    return ThingState.component(text(id, "last_output"));
                }
                return put(id, "last_output", arg == null ? "" : Text.toJson((Component) arg));
            }
            case "setName" -> {
                ((Entity) proxy).customName(arg == null ? null : Component.text((String) arg));
                return null;
            }
            default -> {
                return SKIP;
            }
        }
    }

    // The wood of a boat type.
    private static String wood(Object proxy) {
        String type = ((MagnetiteMob) Proxy.getInvocationHandler(proxy)).type().getKey().getKey();
        return type.replace("_chest_boat", "").replace("_chest_raft", "").replace("_boat", "")
                .replace("_raft", "").toUpperCase(Locale.ROOT);
    }

    private static @Nullable Object boat(int id, Object proxy, String n, @Nullable Object arg) {
        switch (n) {
            case "getWoodType" -> {
                return switch (wood(proxy)) {
                    case "SPRUCE" -> TreeSpecies.REDWOOD;
                    case "BIRCH" -> TreeSpecies.BIRCH;
                    case "JUNGLE" -> TreeSpecies.JUNGLE;
                    case "ACACIA" -> TreeSpecies.ACACIA;
                    case "DARK_OAK" -> TreeSpecies.DARK_OAK;
                    default -> TreeSpecies.GENERIC;
                };
            }
            case "getBoatType" -> {
                String wood = wood(proxy);
                for (Boat.Type t : Boat.Type.values()) {
                    if (t.name().equals(wood)) {
                        return t;
                    }
                }
                return Boat.Type.OAK;
            }
            case "setWoodType", "setBoatType" -> {
                throw new UnsupportedOperationException("Not supported - you must spawn a new entity to change boat type.");
            }
            case "getMaxSpeed" -> {
                return real(id, "boat_max_speed", 0.4);
            }
            case "setMaxSpeed" -> {
                return (Double) arg >= 0 ? put(id, "boat_max_speed", arg) : null;
            }
            case "getOccupiedDeceleration" -> {
                return real(id, "boat_occupied", 0.2);
            }
            case "setOccupiedDeceleration" -> {
                return (Double) arg >= 0 ? put(id, "boat_occupied", arg) : null;
            }
            case "getUnoccupiedDeceleration" -> {
                return real(id, "boat_unoccupied", -1);
            }
            case "setUnoccupiedDeceleration" -> {
                return put(id, "boat_unoccupied", arg);
            }
            case "getWorkOnLand" -> {
                return flag(id, "boat_land");
            }
            case "setWorkOnLand" -> {
                return put(id, "boat_land", arg);
            }
            case "getStatus" -> {
                return Boat.Status.values()[(int) num(id, "boat_status", 0)];
            }
            case "getBoatMaterial" -> {
                Material m = material(proxy);
                return m == null ? Material.OAK_BOAT : m;
            }
            default -> {
                return SKIP;
            }
        }
    }

    private static @Nullable Object hanging(int id, Object proxy, String n, @Nullable Object arg, Object[] a) {
        boolean knot = proxy instanceof LeashHitch;
        switch (n) {
            case "getFacing" -> {
                return knot ? BlockFace.SELF : ThingState.face(num(id, "facing", 3));
            }
            case "getAttachedFace" -> {
                return knot ? BlockFace.SELF : ThingState.face(num(id, "facing", 3)).getOppositeFace();
            }
            case "setFacingDirection" -> {
                BlockFace face = (BlockFace) arg;
                boolean force = a.length > 1 && (Boolean) a[1];
                if (knot) {
                    // A knot has no side to turn to.
                    return a.length > 1 ? Boolean.TRUE : null;
                }
                int dir = ThingState.faceId(face);
                check(dir >= 0 && (dir >= 2 || proxy instanceof ItemFrame), face + " is not a valid facing direction");
                Object ok = set(id, "facing", dir + "," + (force ? 1 : 0));
                boolean done = ok instanceof Number b && b.longValue() != 0;
                return a.length > 1 ? (Object) done : null;
            }
            default -> {
            }
        }
        if (proxy instanceof ItemFrame) {
            switch (n) {
                case "getItem" -> {
                    return item(id, "frame_item");
                }
                case "setItem" -> {
                    boolean sound = a.length < 2 || (Boolean) a[1];
                    return put(id, sound ? "frame_item_sound" : "frame_item", arg == null ? ItemStack.empty() : arg);
                }
                case "getItemDropChance" -> {
                    return (float) real(id, "drop_chance", 1);
                }
                case "setItemDropChance" -> {
                    float chance = (Float) arg;
                    check(chance >= 0 && chance <= 1, "Chance (" + chance + ") outside range [0, 1]");
                    return put(id, "drop_chance", chance);
                }
                case "getRotation" -> {
                    return Rotation.values()[(int) num(id, "frame_rotation", 0) & 7];
                }
                case "setRotation" -> {
                    check(arg != null, "Rotation cannot be null");
                    return put(id, "frame_rotation", ((Rotation) arg).ordinal());
                }
                case "isVisible" -> {
                    return flag(id, "frame_visible");
                }
                case "setVisible" -> {
                    return put(id, "frame_visible", arg);
                }
                case "isFixed" -> {
                    return flag(id, "frame_fixed");
                }
                case "setFixed" -> {
                    return put(id, "frame_fixed", arg);
                }
                default -> {
                }
            }
        }
        if (proxy instanceof Painting) {
            switch (n) {
                case "getArt" -> {
                    NamespacedKey k = NamespacedKey.fromString(text(id, "art"));
                    return k == null ? null : Registry.ART.get(k);
                }
                case "setArt" -> {
                    check(arg != null, "Art cannot be null");
                    boolean force = a.length > 1 && (Boolean) a[1];
                    Object ok = set(id, "art", ((Art) arg).getKey() + "," + (force ? 1 : 0));
                    return ok instanceof Number b && b.longValue() != 0;
                }
                default -> {
                }
            }
        }
        return SKIP;
    }

    private static Vector3f vec3(String[] p, int at) {
        return new Vector3f(Float.parseFloat(p[at]), Float.parseFloat(p[at + 1]), Float.parseFloat(p[at + 2]));
    }

    private static Quaternionf quat(String[] p, int at) {
        return new Quaternionf(Float.parseFloat(p[at]), Float.parseFloat(p[at + 1]), Float.parseFloat(p[at + 2]),
                Float.parseFloat(p[at + 3]));
    }

    private static @Nullable Object display(int id, Object proxy, String n, @Nullable Object arg, Object[] a) {
        switch (n) {
            case "getTransformation" -> {
                String[] p = text(id, "transformation").split(",");
                if (p.length != 14) {
                    return new Transformation(new Vector3f(), new Quaternionf(), new Vector3f(1, 1, 1), new Quaternionf());
                }
                return new Transformation(vec3(p, 0), quat(p, 3), vec3(p, 7), quat(p, 10));
            }
            case "setTransformation" -> {
                Transformation t = (Transformation) arg;
                check(t != null, "Transformation cannot be null");
                Vector3f tr = t.getTranslation();
                Quaternionf l = t.getLeftRotation();
                Vector3f s = t.getScale();
                Quaternionf r = t.getRightRotation();
                return put(id, "transformation", tr.x + "," + tr.y + "," + tr.z + "," + l.x + "," + l.y + "," + l.z
                        + "," + l.w + "," + s.x + "," + s.y + "," + s.z + "," + r.x + "," + r.y + "," + r.z + ","
                        + r.w);
            }
            case "setTransformationMatrix" -> {
                Matrix4f m = (Matrix4f) arg;
                check(m != null, "Matrix cannot be null");
                StringBuilder b = new StringBuilder();
                // Row major.
                for (int row = 0; row < 4; row++) {
                    for (int col = 0; col < 4; col++) {
                        if (!b.isEmpty()) {
                            b.append(',');
                        }
                        b.append(m.get(col, row));
                    }
                }
                return put(id, "matrix", b.toString());
            }
            case "getInterpolationDuration" -> {
                return num(id, "interp_duration", 0);
            }
            case "setInterpolationDuration" -> {
                return put(id, "interp_duration", arg);
            }
            case "getTeleportDuration" -> {
                return num(id, "teleport_duration", 0);
            }
            case "setTeleportDuration" -> {
                int d = (Integer) arg;
                check(d >= 0 && d <= 59, "duration must be a value between 0 and 59 ticks");
                return put(id, "teleport_duration", d);
            }
            case "getViewRange" -> {
                return (float) real(id, "view_range", 1);
            }
            case "setViewRange" -> {
                return put(id, "view_range", arg);
            }
            case "getShadowRadius" -> {
                return (float) real(id, "shadow_radius", 0);
            }
            case "setShadowRadius" -> {
                return put(id, "shadow_radius", arg);
            }
            case "getShadowStrength" -> {
                return (float) real(id, "shadow_strength", 1);
            }
            case "setShadowStrength" -> {
                return put(id, "shadow_strength", arg);
            }
            case "getDisplayWidth" -> {
                return (float) real(id, "width", 0);
            }
            case "setDisplayWidth" -> {
                return put(id, "width", arg);
            }
            case "getDisplayHeight" -> {
                return (float) real(id, "height", 0);
            }
            case "setDisplayHeight" -> {
                return put(id, "height", arg);
            }
            case "getInterpolationDelay" -> {
                return num(id, "interp_delay", 0);
            }
            case "setInterpolationDelay" -> {
                return put(id, "interp_delay", arg);
            }
            case "getBillboard" -> {
                return Display.Billboard.values()[(int) num(id, "billboard", 0) & 3];
            }
            case "setBillboard" -> {
                check(arg != null, "Billboard cannot be null");
                return put(id, "billboard", ((Display.Billboard) arg).ordinal());
            }
            case "getGlowColorOverride" -> {
                long c = num(id, "glow_color", -1);
                return c == -1 ? null : Color.fromARGB((int) c);
            }
            case "setGlowColorOverride" -> {
                return put(id, "glow_color", arg == null ? -1 : ((Color) arg).asARGB());
            }
            case "getBrightness" -> {
                long packed = num(id, "brightness", -1);
                return packed == -1 ? null : new Display.Brightness((int) (packed >> 4) & 15, (int) (packed >> 20) & 15);
            }
            case "setBrightness" -> {
                Display.Brightness b = (Display.Brightness) arg;
                return put(id, "brightness", b == null ? -1 : b.getBlockLight() << 4 | b.getSkyLight() << 20);
            }
            default -> {
            }
        }
        if (proxy instanceof BlockDisplay) {
            if (n.equals("getBlock")) {
                BlockData d = StateBlockData.ofState((int) num(id, "display_block", 0));
                return d == null ? Material.AIR.createBlockData() : d;
            }
            if (n.equals("setBlock")) {
                check(arg != null, "Block cannot be null");
                return put(id, "display_block", StateBlockData.stateOf((BlockData) arg));
            }
        }
        if (proxy instanceof ItemDisplay) {
            switch (n) {
                case "getItemStack" -> {
                    return item(id, "display_item");
                }
                case "setItemStack" -> {
                    return put(id, "display_item", arg == null ? ItemStack.empty() : arg);
                }
                case "getItemDisplayTransform" -> {
                    ItemDisplay.ItemDisplayTransform[] all = ItemDisplay.ItemDisplayTransform.values();
                    int i = (int) num(id, "item_transform", 0);
                    return i >= 0 && i < all.length ? all[i] : ItemDisplay.ItemDisplayTransform.NONE;
                }
                case "setItemDisplayTransform" -> {
                    check(arg != null, "Display cannot be null");
                    return put(id, "item_transform", ((ItemDisplay.ItemDisplayTransform) arg).ordinal());
                }
                default -> {
                }
            }
        }
        if (proxy instanceof TextDisplay) {
            return textDisplay(id, n, arg, a.length == 0);
        }
        return SKIP;
    }

    private static @Nullable Object textDisplay(int id, String n, @Nullable Object arg, boolean getter) {
        int flags = (int) num(id, "text_flags", 0);
        switch (n) {
            case "getText" -> {
                return Text.toLegacy(ThingState.component(text(id, "text")));
            }
            case "setText" -> {
                return put(id, "text", arg == null ? "" : Text.toJson(Text.fromLegacy((String) arg)));
            }
            case "text" -> {
                if (getter) {
                    return ThingState.component(text(id, "text"));
                }
                return put(id, "text", arg == null ? "" : Text.toJson((Component) arg));
            }
            case "getLineWidth" -> {
                return num(id, "line_width", 200);
            }
            case "setLineWidth" -> {
                return put(id, "line_width", arg);
            }
            case "getBackgroundColor" -> {
                int c = (int) num(id, "background", PLAIN_BACKGROUND);
                return c == PLAIN_BACKGROUND ? null : Color.fromARGB(c);
            }
            case "setBackgroundColor" -> {
                return put(id, "background", arg == null ? PLAIN_BACKGROUND : ((Color) arg).asARGB());
            }
            case "getTextOpacity" -> {
                return (byte) num(id, "opacity", -1);
            }
            case "setTextOpacity" -> {
                return put(id, "opacity", arg);
            }
            case "isShadowed" -> {
                return (flags & SHADOW) != 0;
            }
            case "setShadowed" -> {
                return put(id, "text_flags", bit(flags, SHADOW, (Boolean) arg));
            }
            case "isSeeThrough" -> {
                return (flags & SEE_THROUGH) != 0;
            }
            case "setSeeThrough" -> {
                return put(id, "text_flags", bit(flags, SEE_THROUGH, (Boolean) arg));
            }
            case "isDefaultBackground" -> {
                return (flags & DEFAULT_BACKGROUND) != 0;
            }
            case "setDefaultBackground" -> {
                return put(id, "text_flags", bit(flags, DEFAULT_BACKGROUND, (Boolean) arg));
            }
            case "getAlignment" -> {
                if ((flags & ALIGN_LEFT) != 0) {
                    return TextDisplay.TextAlignment.LEFT;
                }
                return (flags & ALIGN_RIGHT) != 0 ? TextDisplay.TextAlignment.RIGHT : TextDisplay.TextAlignment.CENTER;
            }
            case "setAlignment" -> {
                check(arg != null, "Alignment cannot be null");
                int next = flags & ~(ALIGN_LEFT | ALIGN_RIGHT);
                switch ((TextDisplay.TextAlignment) arg) {
                    case LEFT -> next |= ALIGN_LEFT;
                    case RIGHT -> next |= ALIGN_RIGHT;
                    default -> {
                    }
                }
                return put(id, "text_flags", next);
            }
            default -> {
                return SKIP;
            }
        }
    }

    private static int bit(int flags, int bit, boolean on) {
        return on ? flags | bit : flags & ~bit;
    }

    private static Interaction.@Nullable PreviousInteraction previous(String s) {
        int comma = s.indexOf(',');
        if (comma < 0) {
            return null;
        }
        OfflinePlayer player = Bukkit.getOfflinePlayer(UUID.fromString(s.substring(0, comma)));
        long time = Long.parseLong(s.substring(comma + 1));
        return new Interaction.PreviousInteraction() {
            @Override
            public OfflinePlayer getPlayer() {
                return player;
            }

            @Override
            public long getTimestamp() {
                return time;
            }
        };
    }

    private static @Nullable Object interaction(int id, String n, @Nullable Object arg) {
        return switch (n) {
            case "getInteractionWidth" -> (float) real(id, "width", 1);
            case "setInteractionWidth" -> put(id, "width", arg);
            case "getInteractionHeight" -> (float) real(id, "height", 1);
            case "setInteractionHeight" -> put(id, "height", arg);
            case "isResponsive" -> flag(id, "responsive");
            case "setResponsive" -> put(id, "responsive", arg);
            case "getLastAttack" -> previous(text(id, "last_attack"));
            case "getLastInteraction" -> previous(text(id, "last_use"));
            default -> SKIP;
        };
    }

    private static @Nullable Object cloud(int id, String n, @Nullable Object arg, Object[] a) {
        switch (n) {
            case "getDuration" -> {
                return num(id, "duration", 600);
            }
            case "setDuration" -> {
                return put(id, "duration", arg);
            }
            case "getWaitTime" -> {
                return num(id, "wait", 20);
            }
            case "setWaitTime" -> {
                return put(id, "wait", arg);
            }
            case "getReapplicationDelay" -> {
                return num(id, "reapply", 20);
            }
            case "setReapplicationDelay" -> {
                return put(id, "reapply", arg);
            }
            case "getDurationOnUse" -> {
                return num(id, "duration_on_use", 0);
            }
            case "setDurationOnUse" -> {
                return put(id, "duration_on_use", arg);
            }
            case "getRadius" -> {
                return (float) real(id, "radius", 3);
            }
            case "setRadius" -> {
                return put(id, "radius", arg);
            }
            case "getRadiusOnUse" -> {
                return (float) real(id, "radius_on_use", 0);
            }
            case "setRadiusOnUse" -> {
                return put(id, "radius_on_use", arg);
            }
            case "getRadiusPerTick" -> {
                return (float) real(id, "radius_per_tick", 0);
            }
            case "setRadiusPerTick" -> {
                return put(id, "radius_per_tick", arg);
            }
            case "getParticle" -> {
                NamespacedKey k = NamespacedKey.fromString(text(id, "particle"));
                return k == null ? null : Registry.PARTICLE_TYPE.get(k);
            }
            case "setParticle" -> {
                Particle p = (Particle) arg;
                check(p != null, "Particle cannot be null");
                return put(id, "particle", particle(p, a.length > 1 ? a[1] : null));
            }
            case "getBasePotionType" -> {
                return ThingState.potionType(text(id, "base_potion"));
            }
            case "setBasePotionType" -> {
                return put(id, "base_potion", arg == null ? "" : ((PotionType) arg).getKey().toString());
            }
            case "getBasePotionData" -> {
                PotionType t = ThingState.potionType(text(id, "base_potion"));
                return t == null ? null : PotionLevels.data(t);
            }
            case "setBasePotionData" -> {
                return put(id, "base_potion", arg == null ? ""
                        : PotionLevels.type((PotionData) arg).getKey().toString());
            }
            case "getColor" -> {
                return Color.fromRGB((int) num(id, "color", 0) & 0xffffff);
            }
            case "setColor" -> {
                return put(id, "color", arg == null ? 0 : ((Color) arg).asRGB() | 0xff000000);
            }
            case "getSource" -> {
                return entity(num(id, "owner_id", -1)) instanceof ProjectileSource s ? s : null;
            }
            case "setSource" -> {
                return put(id, "owner", arg instanceof LivingEntity l ? l.getEntityId() : -1);
            }
            case "getOwnerUniqueId" -> {
                return ThingState.uuid(text(id, "owner_uuid"));
            }
            case "setOwnerUniqueId" -> {
                return put(id, "owner_uuid", arg == null ? "" : arg.toString());
            }
            default -> {
                return ThingState.customEffects(id, "effects", n, arg, a);
            }
        }
    }

    // A particle with its options as Rust reads them.
    private static String particle(Particle p, @Nullable Object data) {
        String name = p.getKey().toString();
        Class<?> type = p.getDataType();
        if (type == Void.class) {
            return name;
        }
        if (data instanceof Color c) {
            return name + ",color," + c.asARGB();
        }
        if (data instanceof BlockData b) {
            return name + ",block," + StateBlockData.stateOf(b);
        }
        if (data instanceof Particle.DustOptions d) {
            return name + ",dust," + d.getColor().asRGB() + "," + d.getSize();
        }
        if (data == null && type == Color.class) {
            return name;
        }
        throw new IllegalArgumentException("Particle " + p + " needs data of " + type.getSimpleName());
    }

    private static @Nullable Object crystal(int id, Object proxy, String n, @Nullable Object arg) {
        switch (n) {
            case "isShowingBottom" -> {
                return flag(id, "bottom");
            }
            case "setShowingBottom" -> {
                return put(id, "bottom", arg);
            }
            case "getBeamTarget" -> {
                String s = text(id, "beam");
                if (s.isEmpty()) {
                    return null;
                }
                String[] p = s.split(",");
                return new Location(((Entity) proxy).getWorld(), Integer.parseInt(p[0]), Integer.parseInt(p[1]),
                        Integer.parseInt(p[2]));
            }
            case "setBeamTarget" -> {
                Location at = (Location) arg;
                if (at == null) {
                    return put(id, "beam", "");
                }
                check(at.getWorld() == null || at.getWorld().equals(((Entity) proxy).getWorld()),
                        "Cannot set beam target location to different world");
                return put(id, "beam", at.getBlockX() + "," + at.getBlockY() + "," + at.getBlockZ());
            }
            default -> {
                return SKIP;
            }
        }
    }

    private static @Nullable Object lightning(int id, Object proxy, String n, @Nullable Object arg) {
        switch (n) {
            case "isEffect" -> {
                return flag(id, "visual");
            }
            case "getFlashes", "getFlashCount" -> {
                return num(id, "flashes", 0);
            }
            case "setFlashes", "setFlashCount" -> {
                check((Integer) arg >= 0, "Flash count cannot be negative");
                return put(id, "flashes", arg);
            }
            case "getLifeTicks" -> {
                return num(id, "bolt_life", 0);
            }
            case "setLifeTicks" -> {
                return put(id, "bolt_life", arg);
            }
            case "getCausingPlayer" -> {
                return flag(id, "owner_player") && entity(num(id, "owner_id", -1)) instanceof Player p ? p : null;
            }
            case "getCausingEntity" -> {
                return entity(num(id, "owner_id", -1));
            }
            case "setCausingPlayer" -> {
                return put(id, "cause", idOf(arg));
            }
            case "spigot" -> {
                Entity self = (Entity) proxy;
                return new LightningStrike.Spigot() {
                    @Override
                    public boolean isSilent() {
                        return self.isSilent();
                    }
                };
            }
            default -> {
                return SKIP;
            }
        }
    }

    private static @Nullable Object signal(int id, Object proxy, String n, @Nullable Object arg, Object[] a) {
        switch (n) {
            case "getTargetLocation" -> {
                String s = text(id, "eye_target");
                if (s.isEmpty()) {
                    return null;
                }
                Vector v = ThingState.vector(s);
                return new Location(((Entity) proxy).getWorld(), v.getX(), v.getY(), v.getZ());
            }
            case "setTargetLocation" -> {
                Location at = (Location) arg;
                check(at != null, "Location cannot be null");
                check(at.getWorld() == null || at.getWorld().equals(((Entity) proxy).getWorld()),
                        "Cannot target EnderSignal across worlds");
                boolean update = a.length < 2 || (Boolean) a[1];
                String v = at.getX() + "," + at.getY() + "," + at.getZ();
                return put(id, update ? "eye_signal" : "eye_target", v);
            }
            case "getDropItem" -> {
                return flag(id, "eye_drop");
            }
            case "setDropItem" -> {
                return put(id, "eye_drop", arg);
            }
            case "getItem" -> {
                return item(id, "eye_item");
            }
            case "setItem" -> {
                return put(id, "eye_item", arg == null ? ItemStack.empty() : arg);
            }
            case "getDespawnTimer" -> {
                return num(id, "eye_life", 0);
            }
            case "setDespawnTimer" -> {
                return put(id, "eye_life", arg);
            }
            default -> {
                return SKIP;
            }
        }
    }

    private static @Nullable Object ominous(int id, String n, @Nullable Object arg) {
        return switch (n) {
            case "getItem" -> item(id, "spawner_item");
            case "setItem" -> put(id, "spawner_item", arg == null ? ItemStack.empty() : arg);
            case "getSpawnItemAfterTicks" -> num(id, "spawn_after", 0);
            case "setSpawnItemAfterTicks" -> put(id, "spawn_after", arg);
            default -> SKIP;
        };
    }

    // Ties a boat to a holder or unties it without a drop.
    private static boolean leash(int id, Leashable self, @Nullable Entity holder) {
        if (holder == null) {
            if (!self.isLeashed()) {
                return false;
            }
            EntityHost.action(id, EntityHost.LEASH, new byte[0], -1);
            return true;
        }
        if (holder.isDead()) {
            return false;
        }
        EntityHost.action(id, EntityHost.LEASH, new byte[0], holder.getEntityId());
        return true;
    }

    // The dye of a cushion.
    private static @Nullable Object cushion(int id, String n, @Nullable Object arg) {
        return switch (n) {
            case "getColor" -> DyeColor.values()[(int) num(id, "cushion_color", 0) & 15];
            case "setColor" -> {
                check(arg != null, "Color cannot be null");
                yield put(id, "cushion_color", ((DyeColor) arg).ordinal());
            }
            default -> SKIP;
        };
    }

    // Loot table, seed and the Paper refill data of a container entity.
    private static @Nullable Object lootable(int id, Object proxy, String n, @Nullable Object arg, Object[] a) {
        switch (n) {
            case "getLootTable" -> {
                NamespacedKey k = NamespacedKey.fromString(text(id, "loot_table"));
                return k == null ? null : Bukkit.getLootTable(k);
            }
            case "setLootTable" -> {
                LootTable t = (LootTable) arg;
                set(id, "loot_table", t == null ? "" : t.getKey().toString());
                if (a.length > 1) {
                    set(id, "loot_seed", a[1]);
                }
                return null;
            }
            case "setSeed" -> {
                return put(id, "loot_seed", arg);
            }
            case "getSeed" -> {
                return num(id, "loot_seed", 0);
            }
            case "getEntity" -> {
                return proxy;
            }
            case "isRefillEnabled" -> {
                // Paper refills loot only with auto replenish on.
                return false;
            }
            case "hasBeenFilled" -> {
                return lootLong(id, "lastFill", -1) != -1;
            }
            case "getLastFilled" -> {
                return lootLong(id, "lastFill", -1);
            }
            case "getNextRefill" -> {
                return lootLong(id, "nextFill", -1);
            }
            case "setNextRefill" -> {
                Map<String, Object> data = compound(id, "lootable");
                long old = data.get("nextFill") instanceof Number v ? v.longValue() : -1;
                data.put("nextFill", arg);
                set(id, "lootable", Nbt.encode(data));
                return old;
            }
            case "hasPendingRefill" -> {
                long next = lootLong(id, "nextFill", -1);
                return next != -1 && next > lootLong(id, "lastFill", -1);
            }
            case "hasPlayerLooted" -> {
                return looted(id, uuidOf(arg)) != null;
            }
            case "getLastLooted" -> {
                return looted(id, uuidOf(arg));
            }
            case "canPlayerLoot" -> {
                // Paper restricts a second loot by default with no time limit.
                return looted(id, uuidOf(arg)) == null;
            }
            case "setHasPlayerLooted" -> {
                return setLooted(id, uuidOf(arg), (Boolean) a[1]);
            }
            default -> {
                return SKIP;
            }
        }
    }

    private static long lootLong(int id, String key, long fallback) {
        return compound(id, "lootable").get(key) instanceof Number v ? v.longValue() : fallback;
    }

    private static int[] ints(UUID u) {
        long hi = u.getMostSignificantBits();
        long lo = u.getLeastSignificantBits();
        return new int[] {(int) (hi >> 32), (int) hi, (int) (lo >> 32), (int) lo};
    }

    @SuppressWarnings("unchecked")
    private static List<Object> lootedList(Map<String, Object> data) {
        if (data.get("lootedPlayers") instanceof List<?> l) {
            return (List<Object>) l;
        }
        List<Object> list = new ArrayList<>();
        data.put("lootedPlayers", list);
        return list;
    }

    // Alpha of the plain background of text displays.
    private static final int PLAIN_BACKGROUND = 0x40000000;

    private static @Nullable UUID uuidOf(@Nullable Object who) {
        return who instanceof Entity e ? e.getUniqueId() : (UUID) who;
    }

    private static @Nullable Long looted(int id, @Nullable UUID who) {
        if (who == null) {
            return null;
        }
        int[] want = ints(who);
        for (Object o : lootedList(compound(id, "lootable"))) {
            if (o instanceof Map<?, ?> m && m.get("UUID") instanceof int[] u && Arrays.equals(u, want)) {
                return m.get("Time") instanceof Number t ? t.longValue() : 0L;
            }
        }
        return null;
    }

    private static boolean setLooted(int id, UUID who, boolean looted) {
        Map<String, Object> data = compound(id, "lootable");
        List<Object> list = lootedList(data);
        int[] want = ints(who);
        boolean had = list.removeIf(o -> o instanceof Map<?, ?> m && m.get("UUID") instanceof int[] u
                && Arrays.equals(u, want));
        if (looted) {
            Map<String, Object> entry = Nbt.compound();
            entry.put("UUID", want);
            entry.put("Time", System.currentTimeMillis());
            list.add(entry);
        }
        set(id, "lootable", Nbt.encode(data));
        return had;
    }
}
