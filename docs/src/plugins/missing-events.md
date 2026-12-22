# Events that never fire

Magnetite connects every event that Paper sends. A rare cause can still be missing.

The events below are part of the API too. Paper never sends them either, so a plugin can listen to them without an error and hears nothing on both servers.

| Event | Why |
|---|---|
| `AsyncPlayerChatPreviewEvent` | Minecraft removed chat previews. |
| `EntityCreatePortalEvent` | `PortalCreateEvent` replaced it. |
| `IllegalPacketEvent` | Paper documents it as not used. |
| `InventoryEvent` | It is only the base of other events, and those are sent. |
| `PlayerChatTabCompleteEvent` | Clients no longer ask the server to complete chat words. |
