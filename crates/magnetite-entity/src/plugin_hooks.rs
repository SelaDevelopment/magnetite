// Plugin event hooks the host installs.

use magnetite_protocol::Encode;
use magnetite_protocol::types::ItemStack;
use std::sync::OnceLock;

// Declares event ids together with a list of their names.
macro_rules! hook_ids {
    ($($(#[$doc:meta])* $name:ident = $id:literal;)*) => {
        $($(#[$doc])* pub const $name: u16 = $id;)*
        /// Names and ids of the events in the hook table of the bridge.
        pub const TABLE: &[(&str, u16)] = &[$((stringify!($name), $id)),*];
    };
}

/// The same numbers as the game events of the bridge.
pub mod ids {
    hook_ids! {
        /// A player jumps.
        PLAYER_JUMP = 155;
        /// Stacks in equipment slots of a living entity changed.
        EQUIPMENT = 156;
        /// A living entity is about to die and a totem may save it.
        RESURRECT = 157;
        /// A player shears an entity.
        SHEAR = 158;
        /// The respawn point of a player changes.
        SET_SPAWN = 159;
        /// A player lets go of an item in use.
        STOP_USING = 160;
        /// An entity joins a world.
        ADD_TO_WORLD = 161;
        /// An entity is about to leave a world.
        REMOVE_FROM_WORLD = 162;
        /// An entity is pushed by damage.
        KNOCKBACK = 163;
        /// A player ties an entity to a holder.
        LEASH = 164;
        /// A lead comes off an entity.
        UNLEASH = 165;
        /// A player dyes an entity or its collar.
        DYE = 166;
        /// A player presses or releases a movement key.
        INPUT = 167;
        /// A player has respawned.
        POST_RESPAWN = 168;
        /// A block a player broke drops items.
        BLOCK_DROPS = 169;
        /// A player launches with a trident.
        RIPTIDE = 170;
        /// A player is about to attack an entity.
        PRE_ATTACK = 171;
        /// A player picks a block or an entity.
        PICK = 172;
        /// An item of a player starts to cool down.
        COOLDOWN = 173;
        /// A bell is about to ring.
        BELL_RING = 174;
        /// A bell resonates for raiders around it.
        BELL_RESONATE = 175;
        /// A tnt block is about to be lit.
        TNT_PRIME = 176;
        /// The game is about to destroy a block.
        BLOCK_DESTROY = 177;
        /// A piston or a fluid breaks a block.
        BLOCK_BREAK_BLOCK = 178;
        /// The content of a cauldron changes.
        CAULDRON = 179;
        /// An item goes into a composter.
        COMPOST = 180;
        /// A player puts a plant in a flower pot or takes it out.
        FLOWER_POT = 181;
        /// A player puts a book on a lectern.
        LECTERN_INSERT = 182;
        /// A player picks berries off a block.
        HARVEST = 183;
        /// A player shears a block.
        SHEAR_BLOCK = 184;
        /// A dispenser shears an entity.
        DISPENSER_SHEAR = 185;
        /// A dispenser or dropper chose a slot.
        PRE_DISPENSE = 186;
        /// A dispenser or dropper has nothing to give.
        FAILED_DISPENSE = 187;
        /// A vault or trial spawner gives loot.
        DISPENSE_LOOT = 188;
        /// A sculk catalyst blooms.
        SCULK_BLOOM = 189;
        /// A hopper picks up an item entity.
        HOPPER_PICKUP = 190;
        /// A hopper looks for a container.
        HOPPER_SEARCH = 191;
        /// A hopper is about to move an item.
        HOPPER_TRANSFER = 192;
        /// A projectile hits a target block.
        TARGET_HIT = 193;
        /// A campfire starts to cook an item.
        COOK_START = 194;
        /// A player lets go of a block before it breaks.
        DAMAGE_ABORT = 195;
        /// The cracks in a block change.
        BREAK_PROGRESS = 196;
        /// A campfire has cooked an item.
        CAMPFIRE_COOK = 197;
        /// A furnace starts to smelt an item.
        SMELT_START = 198;
        /// A brewing stand starts to brew.
        BREW_START = 199;
        /// A brewing stand is about to change its bottles.
        BREW = 200;
        /// A brewing stand is about to take fuel.
        BREW_FUEL = 201;
        /// A furnace gives the experience it kept.
        FURNACE_EXP = 202;
        /// A beacon lights up or goes out.
        BEACON_STATE = 203;
        /// A beacon gives a player an effect.
        BEACON_EFFECT = 204;
        /// The dragon died and an egg may form.
        EGG_FORM = 205;
        /// A sculk block or a mob hears a game event.
        HEARD = 206;
        /// A vault changes its state.
        VAULT_STATE = 207;
        /// A vault shows another item.
        VAULT_ITEM = 208;
        /// A container checks whether it is locked for a player.
        LOCK_CHECK = 209;
        /// An anvil wears down from use.
        ANVIL_WEAR = 210;
        /// A player turns a page on a lectern.
        LECTERN_PAGE = 211;
        /// A player takes the book of a lectern.
        LECTERN_TAKE = 212;
        /// A sign editor is about to open.
        SIGN_OPEN = 213;
        /// A clicked sign is about to run a command.
        SIGN_COMMAND = 214;
        /// A player clicks a recipe in the recipe book.
        RECIPE_CLICK = 215;
        /// A player opens or filters a recipe book.
        RECIPE_BOOK = 216;
        /// A player picks a trade of a merchant.
        TRADE_SELECT = 217;
        /// A player picks a pattern of a loom.
        LOOM_PATTERN = 218;
        /// A player picks a recipe of a stonecutter.
        STONECUTTER_PICK = 219;
        /// A player made an item.
        ITEM_CRAFTED = 220;
        /// A creative player sets a slot or throws an item.
        CREATIVE_SLOT = 221;
        /// A player scrolls through a bundle.
        BUNDLE_SELECT = 222;
        /// A slot of a player inventory changed.
        SLOT_CHANGE = 223;
        /// A player picks the effects of a beacon.
        BEACON_CHOICE = 224;
        /// A player places an entity.
        ENTITY_PLACE = 225;
        /// A mob jumps.
        ENTITY_JUMP = 226;
        /// A mob looks for a path.
        PATHFIND = 227;
        /// A slime or another cube decides where to go.
        CUBE_MOVE = 228;
        /// A turtle goes home or digs or lays eggs.
        TURTLE = 229;
        /// A witch readies or drinks or throws a potion.
        WITCH_POTION = 230;
        /// The dragon changes its phase.
        DRAGON_PHASE = 231;
        /// The dragon shoots a fireball or breathes a cloud.
        DRAGON_BREATH = 232;
        /// A dragon fireball leaves its cloud.
        DRAGON_FIREBALL = 233;
        /// Lightning charges a creeper.
        CREEPER_POWER = 234;
        /// A creeper is lit.
        CREEPER_IGNITE = 235;
        /// An enderman teleports away.
        ENDERMAN_ESCAPE = 236;
        /// An enderman decides whether a player stares at it.
        ENDERMAN_ATTACK = 237;
        /// A bee enters a hive.
        ENTER_BLOCK = 238;
        /// An animal falls in love.
        LOVE_MODE = 239;
        /// A mob casts a spell.
        SPELL_CAST = 240;
        /// A bottle of experience breaks.
        EXP_BOTTLE = 241;
        /// A firework rocket explodes.
        FIREWORK_EXPLODE = 242;
        /// Lightning turns an entity into another one.
        ZAP = 243;
        /// A zombified piglin gets angry.
        PIGLIN_ANGER = 244;
        /// A sheep grows its wool back.
        WOOL_REGROW = 245;
        /// A villager takes or loses a job.
        CAREER = 246;
        /// A thrown egg breaks.
        EGG_HATCH = 247;
        /// Two experience orbs merge.
        ORB_MERGE = 248;
        /// A skeleton horse trap springs.
        HORSE_TRAP = 249;
        /// A minecart or a sulfur cube is lit.
        ENTITY_IGNITE = 250;
        /// The server is about to try a spawn.
        PRE_SPAWN = 251;
        /// Mobs may spawn around a player this tick.
        NATURAL_SPAWNS = 252;
        /// A client got or lost a chunk.
        PLAYER_CHUNK = 253;
        /// A client is about to get an entity.
        PLAYER_TRACK = 254;
        /// A client lost an entity.
        PLAYER_UNTRACK = 255;
        /// A player gets hungry.
        EXHAUSTION = 256;
        /// A player looks for an arrow to shoot.
        READY_ARROW = 257;
        /// A crossbow is loaded.
        LOAD_CROSSBOW = 258;
        /// A player throws something.
        PLAYER_LAUNCH = 259;
        /// A gliding player uses a rocket.
        ELYTRA_BOOST = 260;
        /// A player picks up an arrow.
        PICKUP_ARROW = 261;
        /// A spectator changes what it looks through.
        SPECTATE = 262;
        /// An attack resets the attack strength.
        COOLDOWN_RESET = 263;
        /// A shield is disabled.
        SHIELD_DISABLE = 264;
        /// A player swaps the held item with what it wears.
        EQUIPMENT_SWAP = 265;
        /// A player sleeps deeply.
        DEEP_SLEEP = 266;
        /// An entity triggers a block by touching it.
        PHYSICAL = 267;
        /// The redstone power of a block changes.
        BLOCK_REDSTONE = 268;
        /// An entity stands in a block that does something to it.
        INSIDE_BLOCK = 269;
        /// An entity stands in a portal.
        PORTAL_ENTER = 270;
        /// An entity stood in a portal long enough.
        PORTAL_READY = 271;
        /// An entity goes through a portal.
        PORTAL_TRAVEL = 272;
        /// An entity goes through an end gateway.
        GATEWAY_TRAVEL = 273;
        /// An entity comes out of a portal.
        PORTAL_EXIT = 274;
        /// A player names an entity with a name tag.
        NAME_ENTITY = 275;
        /// A ridden horse starts a jump.
        HORSE_JUMP = 276;
        /// A player locks or unlocks the age of a baby.
        AGE_LOCK = 277;
        /// A bat falls asleep or wakes.
        BAT_SLEEP = 278;
        /// A puffer fish blows up or shrinks.
        PUFF = 279;
        /// A shulker makes another one.
        SHULKER_DUPLICATE = 280;
        /// An elder guardian curses a player.
        ELDER_CURSE = 281;
        /// A strider starts or stops shivering.
        STRIDER_COLD = 282;
        /// The owner of a pet is told how it died.
        PET_DEATH = 283;
        /// A water bottle breaks near entities.
        WATER_SPLASH = 284;
        /// The number of arrows in a body changes.
        BODY_ARROWS = 285;
        /// An entity lands on a block.
        LAND = 286;
        /// An effect acts on an entity.
        EFFECT_TICK = 287;
        /// An item of a mob wears.
        ITEM_DAMAGE = 288;
        /// An animal sits down or stands up.
        SIT = 289;
        /// A falling attacker hits with a mace.
        SMASH = 290;
        /// A spinning attacker touches an entity.
        SPIN = 291;
        /// An attacker lunges with a spear.
        LUNGE = 292;
        /// Two entities are about to push each other.
        COLLIDE = 293;
        /// A geyser lifts an entity.
        GEYSER = 294;
        /// A mob moved.
        ENTITY_MOVE = 295;
        /// An entity attached to a block breaks.
        ENTITY_BREAK = 296;
        /// A fishing bobber changes its state.
        BOBBER_STATE = 297;
        /// A warden gets angrier at an entity.
        WARDEN_ANGER = 298;
        /// A player feeds a sulfur cube.
        CUBE_SWALLOW = 299;
        /// A copper golem looks at a chest.
        GOLEM_TARGET = 300;
        /// A copper golem compares its item with a chest.
        GOLEM_SORT = 301;
        /// Two animals make an egg.
        FERTILIZE_EGG = 302;
        /// A pattern of blocks turns into a mob.
        CONSTRUCT = 303;
        /// A vehicle runs into a block.
        VEHICLE_BLOCK = 304;
        /// A vehicle ticked.
        VEHICLE_UPDATE = 305;
        /// A game event is about to reach its listeners.
        GAME_EVENT = 306;
        /// A player fills an empty map.
        MAP_FILLED = 307;
        /// A map was made or read from disk.
        MAP_INIT = 308;
        /// A player move is about to be refused.
        FAIL_MOVE = 309;
        /// A login handshake arrives.
        HANDSHAKE = 310;
        /// A player logs in.
        PRE_LOGIN = 311;
        /// A player logs in and older plugins want to know.
        SYNC_PRE_LOGIN = 312;
        /// A player is checked against bans and limits.
        CHECK_LOGIN = 313;
        /// A connection starts its configuration.
        BEGIN_CONFIGURE = 314;
        /// Links are about to be sent.
        LINKS = 315;
        /// The code of conduct is about to be sent.
        CONDUCT = 316;
        /// The place where a player enters is picked.
        ENTRY_PLACE = 317;
        /// A joining player is about to enter its world.
        JOIN_PLACE = 318;
        /// The connection of a player ended.
        CONNECTION_CLOSE = 319;
        /// A player is about to be kicked.
        KICK = 320;
        /// The server list query is answered.
        QUERY = 321;
        /// The whitelist is turned on or off.
        WHITELIST_TOGGLE = 322;
        /// A player joins or leaves the whitelist.
        WHITELIST_STATE = 323;
        /// A command line does not parse.
        UNKNOWN_COMMAND = 324;
        /// The client of a player ended a tick.
        CLIENT_TICK_END = 325;
        /// A player sent the text of a sign.
        UNCHECKED_SIGN = 326;
        /// Command suggestions are about to be sent.
        SUGGESTIONS = 327;
        /// The message of a command is decorated.
        DECORATE = 328;
        /// A structure search starts.
        LOCATE = 329;
        /// The difficulty of a world changes.
        DIFFICULTY = 330;
        /// A game rule is about to change.
        GAME_RULE = 331;
        /// A world border is about to resize.
        BORDER_BOUNDS = 332;
        /// A world border stopped moving.
        BORDER_FINISH = 333;
        /// The center of a world border is about to move.
        BORDER_CENTER = 334;
        /// World generation made a structure start.
        STRUCTURE_START = 335;
        /// A structure start is about to be placed into a chunk.
        STRUCTURE_PLACE = 336;
        /// Plugins change what a structure start places.
        STRUCTURE_TRANSFORM = 337;
        /// The account of a name is about to be looked up.
        BEFORE_LOOKUP = 338;
        /// The account of a name was looked up.
        LOOKED_UP = 339;
        /// The properties of a profile are about to be fetched.
        BEFORE_FILL = 340;
        /// The properties of a profile were fetched.
        FILLED = 341;
        /// The game mode of a player is about to change.
        GAME_MODE = 342;
        /// An old chunk loses a block entity of a type that no longer exists.
        BLOCK_ENTITY_LOST = 343;
        /// A loot container is about to fill again.
        LOOT_REPLENISH = 344;
        /// A player came back to configuration from the game.
        RECONFIGURE = 345;
        /// An entity goes away for a reason.
        ENTITY_REMOVE = 346;
        /// The class a plugin wrote for an entity is asked what it does.
        OWN_ENTITY = 347;
    }

    /// A block spreads to another block.
    pub const BLOCK_SPREAD: u16 = 100;
    /// A block forms by itself or through an entity.
    pub const BLOCK_FORM: u16 = 101;
    /// A block grows.
    pub const BLOCK_GROW: u16 = 102;
    /// A block fades, melts or dies.
    pub const BLOCK_FADE: u16 = 103;
    /// A block catches fire.
    pub const BLOCK_IGNITE: u16 = 104;
    /// A block gets a neighbour update.
    pub const BLOCK_PHYSICS: u16 = 105;
    /// A dispenser or dropper dispenses an item.
    pub const BLOCK_DISPENSE: u16 = 106;
    /// Bone meal grows a block.
    pub const BLOCK_FERTILIZE: u16 = 107;
    /// A player may place a block here.
    pub const BLOCK_CAN_BUILD: u16 = 108;
    /// A fluid changes its level.
    pub const FLUID_LEVEL: u16 = 109;
    /// A sponge soaks up water.
    pub const SPONGE_ABSORB: u16 = 110;
    /// Farmland changes its moisture.
    pub const MOISTURE_CHANGE: u16 = 111;
    /// A note block plays.
    pub const NOTE_PLAY: u16 = 112;
    /// A mob picks or drops its target.
    pub const ENTITY_TARGET: u16 = 113;
    /// An entity changes a block.
    pub const ENTITY_CHANGE_BLOCK: u16 = 114;
    /// An entity regains health.
    pub const REGAIN_HEALTH: u16 = 115;
    /// An entity shoots a bow or crossbow.
    pub const SHOOT_BOW: u16 = 116;
    /// A projectile is launched.
    pub const PROJECTILE_LAUNCH: u16 = 117;
    /// A projectile hits a block or an entity.
    pub const PROJECTILE_HIT: u16 = 118;
    /// A non player entity teleports.
    pub const ENTITY_TELEPORT: u16 = 119;
    /// An entity catches fire.
    pub const COMBUST: u16 = 120;
    /// A potion effect is added.
    pub const POTION_EFFECT: u16 = 121;
    /// A splash or lingering potion breaks.
    pub const POTION_SPLASH: u16 = 122;
    /// Two animals breed or an animal is tamed.
    pub const BREED_TAME: u16 = 123;
    /// An item entity spawns.
    pub const ITEM_SPAWN: u16 = 124;
    /// An item entity despawns of age.
    pub const ITEM_DESPAWN: u16 = 125;
    /// Two item entities merge.
    pub const ITEM_MERGE: u16 = 126;
    /// An explosive is about to explode.
    pub const EXPLOSION_PRIME: u16 = 127;
    /// A mob picks up or drops an item.
    pub const MOB_ITEM: u16 = 128;
    /// An entity air supply changes.
    pub const AIR_CHANGE: u16 = 129;
    /// A villager gets or restocks a trade.
    pub const VILLAGER_TRADE: u16 = 130;
    /// An entity transforms or a slime splits.
    pub const TRANSFORM: u16 = 131;
    /// A vehicle is created.
    pub const VEHICLE: u16 = 132;
    /// Vehicles moved.
    pub const VEHICLE_MOVE: u16 = 133;
    /// A hanging entity is placed or breaks.
    pub const HANGING: u16 = 134;
    /// Weather, thunder or a lightning strike.
    pub const WEATHER: u16 = 135;
    /// A structure grows, a portal forms, the spawn moves or time skips.
    pub const WORLD_CHANGE: u16 = 136;
    /// A client pings the server list.
    pub const SERVER_PING: u16 = 137;
    /// A raid starts, spawns a wave, ends or stops.
    pub const RAID: u16 = 138;
    /// Queued records of batched events.
    pub const BATCH: u16 = 139;
    /// A container is about to get its loot.
    pub const LOOT_GENERATE: u16 = 144;
    /// A player puts an item in an item frame, turns it or takes it out.
    pub const ITEM_FRAME: u16 = 150;
    /// An entity takes another pose.
    pub const POSE: u16 = 147;
}

/// A listener cancelled the event.
pub const CANCELLED: u8 = 1;

/// The host side of the hooks.
pub struct PluginHooks {
    /// True when a plugin listens to the event and this thread may fire it.
    pub listening: fn(u16) -> bool,
    /// True when some listener may change the result.
    pub needs_result: fn(u16) -> bool,
    /// Fires one event and returns the result bytes.
    pub fire: fn(u16, Vec<u8>) -> Option<Vec<u8>>,
    /// Queues one record of a batched event.
    pub queue: fn(u16, Vec<u8>),
    /// World index of the code running on this thread.
    pub dim: fn() -> u8,
}

static HOOKS: OnceLock<PluginHooks> = OnceLock::new();

/// Installs the hooks. The first call wins.
pub fn set_plugin_hooks(hooks: PluginHooks) {
    let _ = HOOKS.set(hooks);
}

/// True when a plugin listens to the event here. Costs one load when no plugin runs.
pub fn listening(kind: u16) -> bool {
    HOOKS.get().is_some_and(|h| (h.listening)(kind))
}

/// True when a listener of the event may cancel or change it.
pub fn needs_result(kind: u16) -> bool {
    HOOKS.get().is_some_and(|h| (h.needs_result)(kind))
}

/// Fires an event. None when nobody listens.
pub fn fire(kind: u16, build: impl FnOnce(&mut Payload)) -> Option<Answer> {
    fire_in(i32::from((HOOKS.get()?.dim)()), kind, build)
}

/// Fires an event of a world. None when nobody listens.
pub fn fire_in(world: i32, kind: u16, build: impl FnOnce(&mut Payload)) -> Option<Answer> {
    let hooks = HOOKS.get().filter(|h| (h.listening)(kind))?;
    let mut p = Payload::default();
    p.int(world);
    build(&mut p);
    (hooks.fire)(kind, p.buf).map(Answer::parse)
}

/// Fires an event whose payload already names its world. None when nobody listens.
pub fn fire_raw(kind: u16, payload: Vec<u8>) -> Option<Vec<u8>> {
    let hooks = HOOKS.get().filter(|h| (h.listening)(kind))?;
    (hooks.fire)(kind, payload)
}

/// True when a listener cancelled the event.
pub fn cancelled(kind: u16, build: impl FnOnce(&mut Payload)) -> bool {
    fire(kind, build).is_some_and(|a| a.cancelled())
}

/// Tells plugins which of the eight equipment slots changed.
pub fn equipment_changed(
    id: i32,
    kind: &str,
    pos: [f64; 3],
    old: &[ItemStack; 8],
    new: &[ItemStack; 8],
) {
    let changed: Vec<usize> = (0..8).filter(|&i| old[i] != new[i]).collect();
    if changed.is_empty() {
        return;
    }
    fire(ids::EQUIPMENT, |p| {
        p.entity(id, kind, pos).int(changed.len() as i32);
        for &i in &changed {
            p.int(i as i32).item(&old[i]).item(&new[i]);
        }
    });
}

/// Asks plugins whether a living entity survives.
pub fn resurrects(id: i32, kind: &str, pos: [f64; 3], hand: Option<u8>) -> bool {
    let asked = fire(ids::RESURRECT, |p| {
        p.entity(id, kind, pos).int(hand.map_or(-1, i32::from));
    });
    match asked {
        Some(a) if !a.is_empty() => !a.cancelled(),
        _ => hand.is_some(),
    }
}

/// Queues one record of a batched event. Records start with the world index.
pub fn queue(kind: u16, build: impl FnOnce(&mut Payload)) {
    let Some(hooks) = HOOKS.get() else {
        return;
    };
    if !(hooks.listening)(kind) {
        return;
    }
    let mut p = Payload::default();
    p.int(i32::from((hooks.dim)()));
    build(&mut p);
    (hooks.queue)(kind, p.buf);
}

/// A little endian event payload.
#[derive(Debug, Default, Clone)]
pub struct Payload {
    buf: Vec<u8>,
}

impl Payload {
    /// Appends a 32 bit int.
    pub fn int(&mut self, v: i32) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }

    /// Appends a 64 bit long.
    pub fn long(&mut self, v: i64) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }

    /// Appends a double as its bits.
    pub fn double(&mut self, v: f64) -> &mut Self {
        self.long(v.to_bits() as i64)
    }

    /// Appends a block position.
    pub fn pos(&mut self, p: [i32; 3]) -> &mut Self {
        self.int(p[0]).int(p[1]).int(p[2])
    }

    /// Appends three doubles.
    pub fn vec(&mut self, v: [f64; 3]) -> &mut Self {
        self.double(v[0]).double(v[1]).double(v[2])
    }

    /// Appends bytes with an int length in front.
    pub fn bytes(&mut self, v: &[u8]) -> &mut Self {
        self.int(v.len() as i32);
        self.buf.extend_from_slice(v);
        self
    }

    /// Appends bytes that already have their form.
    pub fn raw(&mut self, v: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(v);
        self
    }

    /// Appends UTF-8 text with an int length in front.
    pub fn str(&mut self, v: &str) -> &mut Self {
        self.bytes(v.as_bytes())
    }

    /// Appends an item as network codec bytes.
    pub fn item(&mut self, s: &ItemStack) -> &mut Self {
        if s.is_empty() {
            return self.int(0);
        }
        let mut bytes = Vec::new();
        s.encode(&mut bytes);
        self.bytes(&bytes)
    }

    /// Appends an entity reference.
    pub fn entity(&mut self, id: i32, kind: &str, pos: [f64; 3]) -> &mut Self {
        self.int(id).str(kind).vec(pos)
    }
}

/// What plugins answered.
#[derive(Debug, Clone, Default)]
pub struct Answer {
    /// Bit 1 is cancelled and the others depend on the event.
    pub flags: u8,
    rest: Vec<u8>,
    at: usize,
}

impl Answer {
    /// Splits result bytes.
    pub fn parse(bytes: Vec<u8>) -> Self {
        let Some((&flags, _)) = bytes.split_first() else {
            return Self::default();
        };
        Self {
            flags,
            rest: bytes,
            at: 1,
        }
    }

    /// True when a listener cancelled the event.
    pub fn cancelled(&self) -> bool {
        self.flags & CANCELLED != 0
    }

    /// True when Java answered no bytes at all.
    pub fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    /// True when a flag bit is set.
    pub fn has(&self, bit: u8) -> bool {
        self.flags & bit != 0
    }

    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let end = self.at.checked_add(n)?;
        let s = self.rest.get(self.at..end)?;
        self.at = end;
        Some(s)
    }

    /// The next int.
    pub fn int(&mut self) -> Option<i32> {
        self.take(4)
            .map(|b| i32::from_le_bytes(b.try_into().unwrap_or_default()))
    }

    /// The next long.
    pub fn long(&mut self) -> Option<i64> {
        self.take(8)
            .map(|b| i64::from_le_bytes(b.try_into().unwrap_or_default()))
    }

    /// The next double from its bits.
    pub fn double(&mut self) -> Option<f64> {
        self.long().map(|b| f64::from_bits(b as u64))
    }

    /// The next bytes with their length in front.
    pub fn bytes(&mut self) -> Option<Vec<u8>> {
        let n = usize::try_from(self.int()?).ok()?;
        self.take(n).map(<[u8]>::to_vec)
    }

    /// The next text.
    pub fn str(&mut self) -> Option<String> {
        String::from_utf8(self.bytes()?).ok()
    }

    /// The next item.
    pub fn item(&mut self) -> Option<ItemStack> {
        use magnetite_protocol::Decode;
        let b = self.bytes()?;
        if b.is_empty() {
            return Some(ItemStack::empty());
        }
        let mut s = b.as_slice();
        ItemStack::decode(&mut s).ok()
    }
}

/// Hooks for tests that record what block and entity code fires.
pub mod fake {
    use super::{Answer, PluginHooks, set_plugin_hooks};
    use std::cell::{Cell, RefCell};

    type Records = RefCell<Vec<(u16, Vec<u8>)>>;

    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
        static WAIT: Cell<bool> = const { Cell::new(true) };
        static FIRED: Records = const { RefCell::new(Vec::new()) };
        static QUEUED: Records = const { RefCell::new(Vec::new()) };
        static ANSWERS: Records = const { RefCell::new(Vec::new()) };
    }

    fn fire(kind: u16, payload: Vec<u8>) -> Option<Vec<u8>> {
        FIRED.with(|f| f.borrow_mut().push((kind, payload)));
        let answer = ANSWERS.with(|a| {
            a.borrow()
                .iter()
                .rev()
                .find(|(k, _)| *k == kind)
                .map(|(_, b)| b.clone())
        });
        Some(answer.unwrap_or_default())
    }

    fn queue(kind: u16, record: Vec<u8>) {
        QUEUED.with(|q| q.borrow_mut().push((kind, record)));
    }

    /// Installs the fake hooks and makes this thread listen to every event.
    pub fn listen() {
        set_plugin_hooks(PluginHooks {
            listening: |_| ON.with(Cell::get),
            needs_result: |_| WAIT.with(Cell::get),
            fire,
            queue,
            dim: || 0,
        });
        ON.with(|o| o.set(true));
    }

    /// Sets whether listeners may change results on this thread.
    pub fn set_needs_result(wait: bool) {
        WAIT.with(|w| w.set(wait));
    }

    /// Answers later events of a kind with these result bytes.
    pub fn answer(kind: u16, bytes: Vec<u8>) {
        ANSWERS.with(|a| a.borrow_mut().push((kind, bytes)));
    }

    /// Answers later events of a kind with a flag byte and the fields a builder writes.
    pub fn answer_with(kind: u16, flags: u8, build: impl FnOnce(&mut super::Payload)) {
        let mut p = super::Payload::default();
        build(&mut p);
        let mut bytes = vec![flags];
        bytes.extend_from_slice(&p.buf);
        answer(kind, bytes);
    }

    /// Forgets the answers set on this thread.
    pub fn clear_answers() {
        ANSWERS.with(|a| a.borrow_mut().clear());
    }

    /// Takes the payloads fired on this thread.
    pub fn fired() -> Vec<(u16, Vec<u8>)> {
        FIRED.with(|f| std::mem::take(&mut *f.borrow_mut()))
    }

    /// Takes the records queued on this thread.
    pub fn queued() -> Vec<(u16, Vec<u8>)> {
        QUEUED.with(|q| std::mem::take(&mut *q.borrow_mut()))
    }

    /// A reader over a fired payload.
    pub fn read(payload: &[u8]) -> Answer {
        let mut bytes = vec![0];
        bytes.extend_from_slice(payload);
        let mut a = Answer::parse(bytes);
        a.int();
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_hooks_record_and_answer() {
        fake::listen();
        fake::answer(ids::BLOCK_GROW, vec![CANCELLED]);
        assert!(cancelled(ids::BLOCK_GROW, |p| {
            p.pos([1, 2, 3]);
        }));
        let fired = fake::fired();
        assert_eq!(fired.len(), 1);
        let mut r = fake::read(&fired[0].1);
        assert_eq!((r.int(), r.int(), r.int()), (Some(1), Some(2), Some(3)));
        fake::set_needs_result(false);
        assert!(!needs_result(ids::BLOCK_PHYSICS));
        fake::clear_answers();
    }

    #[test]
    fn answers_read_their_fields() {
        let mut p = Payload::default();
        p.int(7).double(1.5).str("ab");
        let mut bytes = vec![CANCELLED | 4];
        bytes.extend_from_slice(&p.buf);
        let mut a = Answer::parse(bytes);
        assert!(a.cancelled());
        assert!(a.has(4));
        assert_eq!(a.int(), Some(7));
        assert_eq!(a.double(), Some(1.5));
        assert_eq!(a.str().as_deref(), Some("ab"));
        assert_eq!(a.int(), None);
        assert!(!Answer::parse(Vec::new()).cancelled());
    }

    #[test]
    fn nothing_fires_without_hooks() {
        assert!(!listening(ids::BLOCK_GROW));
        assert!(
            fire(ids::BLOCK_GROW, |p| {
                p.int(1);
            })
            .is_none()
        );
    }
}
