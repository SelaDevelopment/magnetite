"use strict";

const REPO = "SelaDevelopment/magnetite";

// The font may arrive after the page.
const font = document.querySelector("link[data-font]");
const showFont = () => { font.media = "all"; };
if (font.sheet) showFont();
else font.addEventListener("load", showFont);

// Newest build

const PLATFORMS = [
  { key: "windows", label: "Windows", test: /win/i },
  { key: "linux", label: "Linux", test: /linux|x11/i },
];

function visitorPlatform() {
  const agent = navigator.userAgentData?.platform || navigator.userAgent;
  if (/android/i.test(navigator.userAgent)) return null;
  return PLATFORMS.find((p) => p.test.test(agent)) || null;
}

function ago(date) {
  const seconds = (date.getTime() - Date.now()) / 1000;
  const format = new Intl.RelativeTimeFormat("en", { numeric: "auto" });
  for (const [unit, size] of [["day", 86400], ["hour", 3600], ["minute", 60]]) {
    if (Math.abs(seconds) >= size) return format.format(Math.round(seconds / size), unit);
  }
  return "just now";
}

async function showNewestBuild() {
  const response = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
    headers: { Accept: "application/vnd.github+json" },
  });
  if (!response.ok) return;
  const release = await response.json();
  const match = /^(\d+(?:\.\d+)*)-build\.(\d+)$/.exec(release.tag_name);
  if (!match) return;
  document.getElementById("build").textContent =
    `Build ${match[2]} for Minecraft ${match[1]}, published ${ago(new Date(release.published_at))}`;
  const platform = visitorPlatform();
  const file = platform && release.assets.find((a) => a.name.includes(`-${platform.key}-`));
  if (!file) return;
  const get = document.getElementById("get");
  get.textContent = `Download for ${platform.label}`;
  get.href = file.browser_download_url;
  const other = document.getElementById("get-other");
  other.textContent = "All downloads";
  other.href = "download/";
}

showNewestBuild().catch(() => {
  // The buttons already lead to the download page and the guide.
});

// Comparison

function setUpComparison() {
  const table = document.getElementById("table");
  const chips = document.getElementById("chips");
  const names = [...table.tHead.rows[0].cells].slice(2).map((cell) => cell.textContent);
  const buttons = ["All", ...names].map((name, i) => {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = name;
    button.addEventListener("click", () => show(i));
    chips.append(button);
    return button;
  });

  function show(picked) {
    buttons.forEach((button, i) => button.setAttribute("aria-pressed", String(i === picked)));
    table.classList.toggle("pair", picked > 0);
    for (const row of table.rows) {
      [...row.cells].forEach((cell, i) => {
        cell.hidden = picked > 0 && i > 1 && i !== picked + 1;
      });
    }
  }

  const narrow = window.matchMedia("(max-width: 900px)").matches;
  show(narrow ? names.indexOf("Paper") + 1 : 0);
}

setUpComparison();

// Tile map

const CELLS = 8;
const SLOWED = 40;
const GROUP_MS = (50 * SLOWED) / 4;
const MAX_PLAYERS = 12;
const WATER = 3;

function hash(x, z, seed) {
  let h = Math.imul(x, 374761393) ^ Math.imul(z, 668265263) ^ Math.imul(seed, 1442695041);
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

function noise(x, z, seed) {
  const x0 = Math.floor(x);
  const z0 = Math.floor(z);
  const ease = (t) => t * t * (3 - 2 * t);
  const fx = ease(x - x0);
  const fz = ease(z - z0);
  const near = hash(x0, z0, seed) * (1 - fx) + hash(x0 + 1, z0, seed) * fx;
  const far = hash(x0, z0 + 1, seed) * (1 - fx) + hash(x0 + 1, z0 + 1, seed) * fx;
  return near * (1 - fz) + far * fz;
}

function groundAt(x, z) {
  const h = noise(x / 22, z / 22, 7) * 8 + noise(x / 9, z / 9, 11) * 3 + noise(x / 4, z / 4, 13) - 2;
  return Math.max(0, Math.round(h));
}

function treeAt(x, z) {
  const ground = groundAt(x, z);
  if (ground <= WATER + 1 || noise(x / 14, z / 14, 23) < 0.5) return 0;
  return hash(x, z, 29) > 0.9 ? 2 : 0;
}

function cellAt(x, z) {
  const ground = groundAt(x, z);
  if (ground <= WATER) return { top: WATER, kind: "water" };
  const tree = treeAt(x, z);
  return { top: ground + tree, kind: tree ? "tree" : "land" };
}

const grey = (v) => `rgb(${v},${v},${v})`;

// Shades of the top, the left side and the right side of a column.
function shades(cell, x, z, lit) {
  const grain = Math.round(hash(x, z, 3) * 4);
  let top;
  if (cell.kind === "water") top = lit ? 108 : 18 + grain / 2;
  else if (cell.kind === "tree") top = lit ? 150 : 36 + grain;
  else top = lit ? 168 + cell.top * 6 : 30 + cell.top * 3 + grain;
  return [grey(Math.round(top)), grey(Math.round(top * 0.62)), grey(Math.round(top * 0.45))];
}

class TileMap {
  constructor(box) {
    this.box = box;
    this.canvas = box.querySelector("canvas");
    this.context = this.canvas.getContext("2d");
    this.pins = document.getElementById("pins");
    this.readout = document.getElementById("readout");
    this.players = [];
    this.clock = GROUP_MS / 2;
    this.last = 0;
    this.frame = 0;
    this.visible = true;
    this.paused = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    this.touched = false;
    this.lit = new Map();
  }

  // Cell coordinates to pixels.
  project(x, z, y) {
    return [
      this.originX + (x - z) * this.cell,
      this.originY + (x + z) * this.cell * 0.5 - y * this.cell * 0.6,
    ];
  }

  // Pixels to cell coordinates at the height of the water.
  unproject(px, py) {
    const a = (px - this.originX) / this.cell;
    const b = (py - this.originY + WATER * this.cell * 0.6) / (this.cell * 0.5);
    return [(a + b) / 2, (b - a) / 2];
  }

  resize() {
    const width = this.box.clientWidth;
    const height = this.box.clientHeight;
    if (!width || !height || (width === this.width && height === this.height)) return;
    this.width = width;
    this.height = height;
    this.scale = Math.min(window.devicePixelRatio || 1, 2);
    this.cell = width < 600 ? 5 : Math.min(9, Math.max(6, width / 140));
    this.originX = width / 2;
    this.originY = 0;
    this.canvas.width = Math.round(width * this.scale);
    this.canvas.height = Math.round(height * this.scale);
    this.lit.clear();
    this.drawGround();
    for (const player of this.players) this.keepInside(player);
    this.draw();
  }

  columnPath(context, x, z, top, cell) {
    const [cx, cy] = this.project(x, z, top);
    const w = this.cell;
    const h = this.cell * 0.5;
    const drop = (blocks) => Math.max(0, blocks) * this.cell * 0.6;
    const [a, b, c] = cell;
    const left = drop(top - cellAt(x, z + 1).top);
    const right = drop(top - cellAt(x + 1, z).top);
    if (left) {
      context.fillStyle = b;
      context.beginPath();
      context.moveTo(cx - w, cy + h);
      context.lineTo(cx, cy + 2 * h);
      context.lineTo(cx, cy + 2 * h + left);
      context.lineTo(cx - w, cy + h + left);
      context.fill();
    }
    if (right) {
      context.fillStyle = c;
      context.beginPath();
      context.moveTo(cx + w, cy + h);
      context.lineTo(cx, cy + 2 * h);
      context.lineTo(cx, cy + 2 * h + right);
      context.lineTo(cx + w, cy + h + right);
      context.fill();
    }
    context.fillStyle = a;
    context.beginPath();
    context.moveTo(cx, cy - 0.3);
    context.lineTo(cx + w + 0.4, cy + h);
    context.lineTo(cx, cy + 2 * h + 0.3);
    context.lineTo(cx - w - 0.4, cy + h);
    context.fill();
  }

  layer(width, height) {
    const canvas = document.createElement("canvas");
    canvas.width = Math.ceil(width * this.scale);
    canvas.height = Math.ceil(height * this.scale);
    const context = canvas.getContext("2d");
    context.scale(this.scale, this.scale);
    return [canvas, context];
  }

  drawGround() {
    const [canvas, context] = this.layer(this.width, this.height);
    const margin = 14;
    const sums = this.height / (this.cell * 0.5) + margin * 2;
    const side = Math.ceil(this.width / 2 / this.cell) + 2;
    for (let sum = -margin; sum < sums; sum++) {
      for (let diff = -side; diff <= side; diff++) {
        if ((sum + diff) & 1) continue;
        const x = (sum + diff) / 2;
        const z = (sum - diff) / 2;
        const cell = cellAt(x, z);
        this.columnPath(context, x, z, cell.top, shades(cell, x, z, false));
        this.edge(context, x, z, cell.top);
      }
    }
    this.ground = canvas;
  }

  // Thin lines where two tiles meet.
  edge(context, x, z, top) {
    const west = ((x % CELLS) + CELLS) % CELLS === 0;
    const north = ((z % CELLS) + CELLS) % CELLS === 0;
    if (!west && !north) return;
    const [cx, cy] = this.project(x, z, top);
    context.strokeStyle = "rgba(244,244,244,0.13)";
    context.lineWidth = 1;
    context.beginPath();
    if (west) {
      context.moveTo(cx, cy);
      context.lineTo(cx - this.cell, cy + this.cell * 0.5);
    }
    if (north) {
      context.moveTo(cx, cy);
      context.lineTo(cx + this.cell, cy + this.cell * 0.5);
    }
    context.stroke();
  }

  // The bright picture of one tile.
  litTile(tx, tz) {
    const key = `${tx},${tz}`;
    const known = this.lit.get(key);
    if (known) return known;
    const x0 = tx * CELLS;
    const z0 = tz * CELLS;
    const half = CELLS * this.cell;
    const rise = 16 * this.cell * 0.6;
    const [px, py] = this.project(x0, z0, 0);
    const left = Math.floor(px - half - 1);
    const top = Math.floor(py - rise);
    const [canvas, context] = this.layer(half * 2 + 2, half + rise + this.cell * 4);
    context.translate(-left, -top);
    for (let sum = 0; sum < CELLS * 2 + 12; sum++) {
      for (let i = Math.max(0, sum - CELLS - 5); i <= Math.min(sum, CELLS + 5); i++) {
        const j = sum - i;
        const own = i < CELLS && j < CELLS;
        const x = x0 + i;
        const z = z0 + j;
        const cell = cellAt(x, z);
        context.globalCompositeOperation = own ? "source-over" : "destination-out";
        this.columnPath(context, x, z, cell.top, shades(cell, x, z, true));
      }
    }
    const tile = { canvas, left, top };
    this.lit.set(key, tile);
    return tile;
  }

  // Every tile within four chunks of a player.
  activeTiles() {
    const groups = [new Map(), new Map(), new Map(), new Map()];
    for (const player of this.players) {
      const tx = Math.floor(player.x / CELLS);
      const tz = Math.floor(player.z / CELLS);
      for (let x = tx - 1; x <= tx + 1; x++) {
        for (let z = tz - 1; z <= tz + 1; z++) {
          groups[(x & 1) | ((z & 1) << 1)].set(`${x},${z}`, [x, z]);
        }
      }
    }
    return groups.map((group) => [...group.values()]);
  }

  draw() {
    if (!this.ground) return;
    const context = this.context;
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.globalAlpha = 1;
    context.drawImage(this.ground, 0, 0);
    context.scale(this.scale, this.scale);
    const groups = this.activeTiles();
    const step = this.clock / GROUP_MS;
    const now = Math.floor(step) % 4;
    const part = step % 1;
    groups.forEach((tiles, group) => {
      let light = 0.12;
      if (group === now) light += 0.5 * Math.min(1, part * 5);
      else if (group === (now + 3) % 4) light += 0.5 * Math.max(0, 1 - part * 2.5);
      context.globalAlpha = light;
      for (const [tx, tz] of tiles) {
        const tile = this.litTile(tx, tz);
        const { canvas, left, top } = tile;
        context.drawImage(canvas, left, top, canvas.width / this.scale, canvas.height / this.scale);
      }
    });
    context.globalAlpha = 1;
    const total = groups.reduce((sum, tiles) => sum + tiles.length, 0);
    const lines = [
      `Group ${now + 1} of 4`,
      `${groups[now].length} of ${total} tiles ticking together`,
    ];
    if (!this.touched) lines.push("Click the map to place a player");
    const text = lines.join("\n");
    if (this.readout.textContent !== text) this.readout.textContent = text;
    for (const player of this.players) this.placePin(player);
  }

  placePin(player) {
    const [px, py] = this.project(player.x, player.z, cellAt(Math.floor(player.x), Math.floor(player.z)).top);
    player.shownY = player.shownY === undefined || this.paused ? py : player.shownY + (py - player.shownY) * 0.2;
    player.pin.style.transform = `translate(${px.toFixed(1)}px, ${player.shownY.toFixed(1)}px)`;
  }

  inside(x, z) {
    const [px, py] = this.project(x, z, WATER);
    return px > 40 && px < this.width - 40 && py > 70 && py < this.height - 90;
  }

  randomSpot() {
    const px = 60 + Math.random() * Math.max(1, this.width - 120);
    const py = 90 + Math.random() * Math.max(1, this.height - 200);
    return this.unproject(px, py);
  }

  keepInside(player) {
    if (!this.inside(player.x, player.z)) [player.x, player.z] = this.randomSpot();
    player.goal = this.randomSpot();
    player.shownY = undefined;
  }

  addPlayer(spot) {
    if (this.players.length >= MAX_PLAYERS) this.removePlayer(0);
    const pin = document.createElement("div");
    const label = document.createElement("span");
    pin.className = "pin";
    pin.append(label);
    this.pins.append(pin);
    const [x, z] = spot || this.randomSpot();
    this.players.push({ x, z, goal: this.randomSpot(), pin });
    this.updateCount();
  }

  removePlayer(index) {
    const [player] = this.players.splice(index, 1);
    player?.pin.remove();
    this.updateCount();
  }

  updateCount() {
    const count = this.players.length;
    this.players.forEach((player, i) => {
      player.pin.firstChild.textContent = String(i + 1);
    });
    document.getElementById("count").textContent = count === 1 ? "1 player" : `${count} players`;
    document.getElementById("less").disabled = count <= 1;
    document.getElementById("more").disabled = count >= MAX_PLAYERS;
  }

  walk(seconds) {
    for (const player of this.players) {
      const dx = player.goal[0] - player.x;
      const dz = player.goal[1] - player.z;
      const distance = Math.hypot(dx, dz);
      const stride = 1.6 * seconds;
      if (distance <= stride) {
        player.goal = this.randomSpot();
      } else {
        player.x += (dx / distance) * stride;
        player.z += (dz / distance) * stride;
      }
    }
  }

  run() {
    if (this.frame || this.paused || !this.visible || document.hidden) return;
    this.last = performance.now();
    const step = (time) => {
      this.frame = 0;
      if (this.paused || !this.visible || document.hidden) return;
      const passed = Math.min(100, time - this.last);
      this.last = time;
      this.clock += passed;
      this.walk(passed / 1000);
      this.draw();
      this.frame = requestAnimationFrame(step);
    };
    this.frame = requestAnimationFrame(step);
  }

  start() {
    const pause = document.getElementById("pause");
    const label = () => {
      pause.textContent = this.paused ? "Play" : "Pause";
    };
    this.resize();
    for (const [x, y] of [[0.3, 0.3], [0.66, 0.24], [0.76, 0.58], [0.36, 0.66]]) {
      this.addPlayer(this.unproject(this.width * x, this.height * y));
    }
    label();
    this.draw();
    pause.addEventListener("click", () => {
      this.paused = !this.paused;
      label();
      this.run();
    });
    document.getElementById("more").addEventListener("click", () => {
      this.addPlayer();
      this.draw();
    });
    document.getElementById("less").addEventListener("click", () => {
      this.removePlayer(this.players.length - 1);
      this.draw();
    });
    this.canvas.addEventListener("click", (event) => {
      this.touched = true;
      const area = this.canvas.getBoundingClientRect();
      this.addPlayer(this.unproject(event.clientX - area.left, event.clientY - area.top));
      this.draw();
    });
    new ResizeObserver(() => this.resize()).observe(this.box);
    new IntersectionObserver(([entry]) => {
      this.visible = entry.isIntersecting;
      this.run();
    }).observe(this.box);
    document.addEventListener("visibilitychange", () => this.run());
    this.run();
  }
}

new TileMap(document.getElementById("map")).start();
