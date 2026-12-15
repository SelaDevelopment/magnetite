# Events that do not fire yet

Plugins can listen to these events without an error, but Magnetite never sends them. The other events are connected, but not each of them has been checked for every cause yet.

A plugin that loads without errors and still misses a feature often waits for one of these.

## Still to do

| Event | What is missing |
|---|---|
| `AsyncServerDataFixerRemoveBlockEntityEvent` | Old block data that Minecraft no longer uses is removed without telling plugins. |
| `LootableInventoryReplenishEvent` | There is no option to refill loot containers. Paper has one that is off by default. |
| `PlayerConnectionReconfigureEvent` | A player cannot go back to the configuration phase yet. |

## Not sent by Paper either

| Event | Why |
|---|---|
| `AsyncPlayerChatPreviewEvent` | Minecraft removed chat previews. |
| `EntityCreatePortalEvent` | `PortalCreateEvent` replaced it. |
| `IllegalPacketEvent` | Paper documents it as not used. |
| `InventoryEvent` | It is only the base of other events, and those are sent. |
| `PlayerChatTabCompleteEvent` | Clients no longer ask the server to complete chat words. |
