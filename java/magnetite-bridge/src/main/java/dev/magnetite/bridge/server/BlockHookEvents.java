package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.world.StateBlockData;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import org.bukkit.Instrument;
import org.bukkit.Note;
import org.bukkit.block.Block;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.Entity;
import org.bukkit.event.Cancellable;
import org.bukkit.event.Event;
import org.bukkit.event.block.BlockCanBuildEvent;
import org.bukkit.event.block.BlockDispenseEvent;
import org.bukkit.event.block.BlockFadeEvent;
import org.bukkit.event.block.BlockFertilizeEvent;
import org.bukkit.event.block.BlockFormEvent;
import org.bukkit.event.block.BlockGrowEvent;
import org.bukkit.event.block.BlockIgniteEvent;
import org.bukkit.event.block.BlockPhysicsEvent;
import org.bukkit.event.block.BlockSpreadEvent;
import org.bukkit.event.block.EntityBlockFormEvent;
import org.bukkit.event.block.FluidLevelChangeEvent;
import org.bukkit.event.block.MoistureChangeEvent;
import org.bukkit.event.block.NotePlayEvent;
import org.bukkit.event.block.SpongeAbsorbEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.util.Vector;

/** Block events 100 to 112, payloads after the world index as the ABI document lists them. */
@SuppressWarnings({"deprecation", "removal"})
final class BlockHookEvents {

    // Vanilla note block instruments in property order, the order of the Bukkit enum.
    private static final String[] INSTRUMENTS = {"harp", "basedrum", "snare", "hat", "bass", "flute", "bell",
        "guitar", "chime", "xylophone", "iron_xylophone", "cow_bell", "didgeridoo", "bit", "banjo", "pling",
        "trumpet", "trumpet_exposed", "trumpet_oxidized", "trumpet_weathered", "zombie", "skeleton", "creeper",
        "dragon", "wither_skeleton", "piglin", "custom_head"};

    private BlockHookEvents() {
    }

    static byte[] handle(MagnetiteServer server, GameEvent kind, byte[] payload) {
        EventIn e = new EventIn(server, payload);
        return switch (kind) {
            case BLOCK_SPREAD, BLOCK_FORM, BLOCK_GROW, BLOCK_FADE, FLUID_LEVEL, MOISTURE_CHANGE -> change(e, kind);
            case BLOCK_IGNITE -> ignite(e);
            case BLOCK_PHYSICS -> physics(e);
            case BLOCK_DISPENSE -> dispense(e);
            case BLOCK_FERTILIZE -> fertilize(e);
            case BLOCK_CAN_BUILD -> canBuild(e);
            case SPONGE_ABSORB -> sponge(e);
            case NOTE_PLAY -> note(e);
            default -> new byte[0];
        };
    }

    static void call(EventIn e, Event event) {
        e.server.plugins().callEvent(event);
    }

    // Block, new state, then the source or forming entity. Result cancel then the state to set.
    private static byte[] change(EventIn e, GameEvent kind) {
        Block block = e.block();
        int state = e.i32();
        BlockState next = e.state(block, state);
        Event event = switch (kind) {
            case BLOCK_SPREAD -> new BlockSpreadEvent(block, e.block(), next);
            case BLOCK_FORM -> {
                Entity by = e.hasMore() ? e.entity() : null;
                yield by != null ? new EntityBlockFormEvent(by, block, next) : new BlockFormEvent(block, next);
            }
            case BLOCK_GROW -> new BlockGrowEvent(block, next);
            case BLOCK_FADE -> new BlockFadeEvent(block, next);
            case MOISTURE_CHANGE -> new MoistureChangeEvent(block, next);
            default -> new FluidLevelChangeEvent(block, e.data(state));
        };
        call(e, event);
        int now = switch (event) {
            case BlockGrowEvent grow -> EventIn.stateOf(grow.getNewState());
            case BlockFadeEvent fade -> EventIn.stateOf(fade.getNewState());
            case MoistureChangeEvent moisture -> EventIn.stateOf(moisture.getNewState());
            case FluidLevelChangeEvent fluid -> StateBlockData.stateOf(fluid.getNewData());
            default -> state;
        };
        return EventIn.result(((Cancellable) event).isCancelled()).i32(now).toBytes();
    }

    private static final BlockIgniteEvent.IgniteCause[] CAUSES = {BlockIgniteEvent.IgniteCause.LAVA,
        BlockIgniteEvent.IgniteCause.FLINT_AND_STEEL, BlockIgniteEvent.IgniteCause.SPREAD,
        BlockIgniteEvent.IgniteCause.LIGHTNING, BlockIgniteEvent.IgniteCause.FIREBALL,
        BlockIgniteEvent.IgniteCause.ENDER_CRYSTAL, BlockIgniteEvent.IgniteCause.EXPLOSION,
        BlockIgniteEvent.IgniteCause.ARROW};

    // Block, cause, a flag with the igniting block, then the igniting entity. Result cancel.
    private static byte[] ignite(EventIn e) {
        Block block = e.block();
        int cause = e.i32();
        Block from = e.flag() ? e.block() : null;
        Entity by = e.entity();
        BlockIgniteEvent event = new BlockIgniteEvent(block, CAUSES[Math.floorMod(cause, CAUSES.length)], by, from);
        call(e, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    // Block, its state, then the block whose change caused the update. Result cancel.
    private static byte[] physics(EventIn e) {
        Block block = e.block();
        BlockData changed = e.data(e.i32());
        BlockPhysicsEvent event = new BlockPhysicsEvent(block, changed, e.i32(), e.i32(), e.i32());
        call(e, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    // Block, item and velocity. Result cancel, the item and the velocity after listeners.
    private static byte[] dispense(EventIn e) {
        Block block = e.block();
        ItemStack item = e.item();
        double[] v = e.vec();
        BlockDispenseEvent event = new BlockDispenseEvent(block, item, new Vector(v[0], v[1], v[2]));
        call(e, event);
        Vector to = event.getVelocity();
        Wire.Writer out = EventIn.result(event.isCancelled())
                .bytes(ItemCodec.encode(event.getItem()));
        EventIn.dbl(EventIn.dbl(EventIn.dbl(out, to.getX()), to.getY()), to.getZ());
        return out.toBytes();
    }

    private static List<BlockState> states(EventIn e) {
        int n = e.i32();
        List<BlockState> out = new ArrayList<>(Math.max(n, 0));
        for (int i = 0; i < n; i++) {
            out.add(e.blockState());
        }
        return out;
    }

    private static Wire.Writer states(Wire.Writer out, List<BlockState> list) {
        out.i32(list.size());
        for (BlockState s : list) {
            out.i32(s.getX()).i32(s.getY()).i32(s.getZ()).i32(EventIn.stateOf(s));
        }
        return out;
    }

    // Block, player or minus one, then changed blocks with new states. Result cancel then blocks.
    private static byte[] fertilize(EventIn e) {
        Block block = e.block();
        MagnetitePlayer player = e.player(e.i32());
        List<BlockState> blocks = states(e);
        BlockFertilizeEvent event = new BlockFertilizeEvent(block, player, blocks);
        call(e, event);
        return states(EventIn.result(event.isCancelled()), event.getBlocks()).toBytes();
    }

    // Block, player or minus one, wanted state, buildable flag and hand. Result the buildable flag.
    private static byte[] canBuild(EventIn e) {
        Block block = e.block();
        MagnetitePlayer player = e.player(e.i32());
        BlockData data = e.data(e.i32());
        boolean can = e.flag();
        EquipmentSlot hand = e.i32() == 1 ? EquipmentSlot.OFF_HAND : EquipmentSlot.HAND;
        BlockCanBuildEvent event = new BlockCanBuildEvent(block, player, data, can, hand);
        call(e, event);
        return EventIn.result(false).i32(event.isBuildable() ? 1 : 0).toBytes();
    }

    // Sponge block, then the water blocks with the states they become. Result cancel and the list.
    private static byte[] sponge(EventIn e) {
        Block block = e.block();
        List<BlockState> blocks = states(e);
        SpongeAbsorbEvent event = new SpongeAbsorbEvent(block, blocks);
        call(e, event);
        return states(EventIn.result(event.isCancelled()), event.getBlocks()).toBytes();
    }

    // Block, instrument name and note. Result cancel, then the instrument name and note to play.
    private static byte[] note(EventIn e) {
        Block block = e.block();
        String name = e.text();
        int note = e.i32();
        int index = Arrays.asList(INSTRUMENTS).indexOf(name);
        Instrument instrument = Instrument.values()[Math.max(index, 0)];
        NotePlayEvent event = new NotePlayEvent(block, instrument, new Note(Math.clamp(note, 0, 24)));
        call(e, event);
        int now = event.getInstrument().ordinal();
        String out = now < INSTRUMENTS.length ? INSTRUMENTS[now] : name;
        return EventIn.result(event.isCancelled()).text(out).i32(event.getNote().getId()).toBytes();
    }
}
