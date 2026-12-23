# Maps in the Java API

The map service draws on the saved colors of a map. Plugins use it for screens, slideshows and pictures that change often.

```java
MapService maps = Magnetite.server().maps();

byte[] picture = new byte[MapService.SIZE * MapService.SIZE];
// Fill it row by row from the top left with map colors.
maps.draw(view, picture);

// Only a part of the map, here 16 by 8 pixels at 32, 40.
maps.draw(view, 32, 40, 16, 8, part);
```

## Rules

- draw runs on the Server thread. Other threads get IllegalStateException.
- The colors are the bytes of MapPalette or MapView renderers.
- draw returns true when at least one pixel changed.
- colors(map) returns a copy of the saved colors.
- The picture is saved with the map and survives a restart.

## Cost

- Rust compares the new colors with the saved ones and keeps the smallest rectangle that changed. Equal pictures cost nothing on the network.
- Players who already have the picture get only that rectangle, at once and as one shared packet.
- Players who see the map for the first time get the whole picture as usual.

## Compared with a MapRenderer

A Bukkit MapRenderer runs in Java for each update, and for each player when it is contextual. It still works on Magnetite. Use the map service when the plugin already has the finished pixels.

Lock the map, or a player who holds it draws the land over your picture. Remove renderers of other plugins for the same reason.

```java
view.setLocked(true);
```
