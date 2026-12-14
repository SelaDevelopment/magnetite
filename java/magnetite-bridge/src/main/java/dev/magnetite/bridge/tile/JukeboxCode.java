package dev.magnetite.bridge.tile;

import org.bukkit.Material;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.data.type.Jukebox;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The Jukebox methods over the saved record and the song that plays. */
final class JukeboxCode implements TileCode {

    /** Puts the saved record in again, so its song starts or the old one stops. */
    static final int RELOAD = 3;

    private static final int START = 0;
    private static final int STOP = 1;
    private static final int EJECT = 2;
    private static final String RECORD = "RecordItem";

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getPlaying" -> {
                return t.item(RECORD).getType();
            }
            case "setPlaying" -> {
                Material disc = (Material) a[0];
                record(t, disc == null || !disc.isItem() ? ItemStack.empty() : new ItemStack(disc));
                return null;
            }
            case "hasRecord" -> {
                return t.block() instanceof Jukebox j && j.hasRecord() && !t.item(RECORD).isEmpty();
            }
            case "getRecord" -> {
                return t.item(RECORD);
            }
            case "setRecord" -> {
                record(t, (ItemStack) a[0]);
                return null;
            }
            case "isPlaying" -> {
                t.requirePlaced();
                return t.act(TileAction.SONG_PLAYS, 0, 0) != 0;
            }
            case "startPlaying" -> {
                t.requirePlaced();
                return t.act(TileAction.SONG, START, 0) != 0;
            }
            case "stopPlaying" -> {
                t.requirePlaced();
                t.act(TileAction.SONG, STOP, 0);
                return null;
            }
            case "eject" -> {
                return t.act(TileAction.SONG, EJECT, 0) != 0;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static void record(TileAccess t, @Nullable ItemStack disc) {
        t.item(RECORD, disc);
        BlockData block = t.block();
        if (block instanceof Jukebox j) {
            j.setHasRecord(disc != null && !disc.isEmpty());
            t.block(block);
        }
    }
}
