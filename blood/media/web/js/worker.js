// The thread of a call: engine, connections, codecs and tiles. Timers of a worker go on when the
// page is in the background, and a busy page does not make a voice stutter.
import { Engine, now } from "./engine.js";
import { openWebTransport, openWebSocket } from "./link.js";
import { Coder, Source, Tile, beginWith } from "./pictures.js";

const TURN = 5;
let engine, join, url, wsUrl, blocked = false, over = false, timer = 0;
const links = {};
const coders = new Map();
const sources = {};
const tiles = new Map();
let synthetic = null;

const tell = (name, fields = {}) => postMessage([name, fields]);
const other = (lane) => (lane === "Main" ? "Sound" : "Main");
const codersOf = (source) => [...coders.values()].filter((c) => c.slot.startsWith(source));

// ---- what the engine asks for ----

function obey(acts) {
  for (const [name, a, data] of acts) DO[name](a, data);
}

async function connect(lane) {
  const mine = { ready: false, dead: false };
  links[lane] = mine;
  const events = {
    url, wsUrl, hashes: join.hashes,
    onObject: (object) => { if (links[lane] === mine) obey(engine.receive(lane, object)); },
    onClose: () => { if (links[lane] === mine) { links[lane] = null; obey(engine.down(lane)); } },
  };
  let link;
  try {
    try {
      if (blocked || !("WebTransport" in globalThis)) throw new Error("no WebTransport");
      link = await openWebTransport(events);
    } catch (e) {
      link = await openWebSocket(events);
      if (!blocked) tell("Detour", { why: e.message });
      blocked = true;
    }
  } catch (e) {
    // UDP may work again next time, for example in another network.
    blocked = false;
    return events.onClose();
  }
  if (links[lane] !== mine) return void link.close();
  mine.link = link;
  tell("Way", { lane, kind: link.kind });
  obey(engine.up(lane));
}

const DO = {
  Connect: ({ lane }) => void connect(lane),
  Disconnect({ lane }) {
    const mine = links[lane];
    links[lane] = null;
    const done = mine?.link?.close();
    if (over && !links[other(lane)]) Promise.resolve(done).then(finish);
  },
  Send: ({ lane, sure, slot, picture }, data) => links[lane]?.link?.send(sure, slot, picture, data),
  Forget: ({ slot }) => links.Main?.link?.forget(slot),
  Code({ slot, width, height, fps, bits }) {
    if (!coders.has(slot)) coders.set(slot, new Coder(slot, (...picture) => { if (coders.has(slot)) obey(engine.picture(...picture)); }, (why) => tell("Trouble", { what: "encoder", why })));
    coders.get(slot).code({ width, height, fps, bits });
  },
  Key({ slot }) { const c = coders.get(slot); if (c) c.key = true; },
  Stop({ slot }) { coders.get(slot)?.shut(); coders.delete(slot); },
  Gauge: (fields) => tell("Gauge", fields),
  Quiet: () => tell("Quiet"),
  Unknown: ({ wish }) => tell("Trouble", { what: "wish", why: wish }),
  Load: ({ model }) => void load(model),
  Decode: (a, data) => tile(a.seat, a.source).decode(a, data),
  Blank({ seat, source }) { tiles.get(`${seat} ${source}`)?.shut(); tell("Blank", { seat, source }); },
  Tell({ event }) {
    // An event without fields is only its name.
    const [name, fields] = typeof event === "string" ? [event, {}] : Object.entries(event)[0];
    if (name === "Ended") end();
    // The server has ended what is not allowed any more; the devices have to go dark too.
    if (name === "Rights") { const r = fields[0]; if (!r.camera) drop("Camera"); if (!r.live) drop("Live"); }
    tell(name, name === "Rights" || name === "Cleaning" ? fields[0] : fields);
  },
};

async function load(model) {
  let bytes = new Uint8Array(0);
  // The engine gives up after 8 s and asks again later; the browser keeps what it has.
  try {
    const answer = await fetch(new URL(`./${model.toLowerCase()}.weights`, import.meta.url), { signal: AbortSignal.timeout(20_000) });
    if (answer.ok) bytes = new Uint8Array(await answer.arrayBuffer());
  } catch {}
  if (engine) obey(engine.loaded(model, bytes));
}

function tile(seat, source) {
  const key = `${seat} ${source}`;
  if (!tiles.has(key)) tiles.set(key, new Tile(() => obey(engine.broke(seat, source)), (why) => tell("Trouble", { what: "decoder", why }), synthetic && ((frame, taken, at) => synthetic.saw(seat, source, frame, taken, at))));
  return tiles.get(key);
}

function drop(source) {
  sources[source]?.close();
  if (sources[source]) tell("Dark", { source });
  sources[source] = null;
}

function end() {
  over = true;
  drop("Camera");
  drop("Live");
}

function finish() {
  if (!engine) return;
  clearInterval(timer);
  for (const c of coders.values()) c.shut();
  for (const t of tiles.values()) t.shut();
  engine.close();
  engine = null;
  tell("Closed");
}

function turn() {
  if (!engine) return;
  obey(engine.onTime());
  synthetic?.turn();
  for (const name of ["Camera", "Live"]) sources[name]?.look(codersOf(name));
  const at = now();
  for (const t of tiles.values()) t.present(at);
}

// ---- what the page sends ----

function pictures(source, frame) {
  const s = sources[source];
  if (!s || !engine) return frame.close();
  const wanted = codersOf(source).filter((c) => engine.wantsPicture(c.slot));
  s.take(frame, wanted);
}

const HEAR = {
  async Start({ module, join: j, host, ws, detour, synthetic: how }) {
    join = j;
    url = join && `https://${host}:${join.udp}/media`;
    wsUrl = ws;
    blocked = Boolean(detour);
    engine = await Engine.load(module);
    if (how?.codec) beginWith(how.codec);
    if (how) synthetic = (await import("./synthetic.js")).pretend(how, { engine, obey, pictures, tell });
    obey(join ? engine.open(join.ticket) : engine.alone());
    timer = setInterval(turn, TURN);
  },
  Wish({ wish }) {
    if (wish.Share && !wish.Share.width) drop(wish.Share.source);
    obey(engine.wish(wish));
  },
  Canvas({ seat, source, canvas }) { tile(seat, source).canvas = canvas; },
  // Ports of the sound worklets: samples of 10 ms come and go.
  Microphone({ port }) { port.onmessage = ({ data }) => { if (engine) obey(engine.microphone(data)); }; },
  LiveSound({ port }) { port.onmessage = ({ data }) => { if (engine) obey(engine.liveSound(data)); }; },
  Speaker({ port }) {
    port.onmessage = ({ data: blocks }) => {
      for (let i = 0; i < blocks && engine; i++) { const pcm = engine.play(); port.postMessage(pcm, [pcm.buffer]); }
    };
  },
  // A camera or screen: as a stream of frames, as a track (Safari has the processor only here), or
  // frame by frame from the page.
  Pictures({ source, stream, track }) {
    drop(source);
    const s = (sources[source] = new Source());
    const frames = stream ?? (track && new MediaStreamTrackProcessor({ track }).readable);
    if (!frames) return;
    const reader = frames.getReader();
    s.stop = () => { reader.cancel().catch(() => {}); track?.stop(); };
    (async () => {
      for (;;) {
        const { value, done } = await reader.read();
        if (done) return;
        if (sources[source] !== s) return value.close();
        pictures(source, value);
      }
    })().catch(() => {});
  },
  Frame({ source, frame }) { pictures(source, frame); },
  State() { if (engine) tell("State", { ...engine.state(), links: { Main: links.Main?.link?.kind, Sound: links.Sound?.link?.kind }, seen: synthetic?.seen() }); },
  // The page wants it over at once, also when the server does not answer.
  Close() { over = true; if (!join) return finish(); if (engine) obey(engine.wish({ Leave: {} })); setTimeout(finish, 1000); },
};

// What the page sends while the engine still loads waits for it, in order.
let started;

onmessage = async ({ data: [name, fields] }) => {
  try {
    if (name === "Start") return void (await (started = HEAR.Start(fields)));
    await started;
    if (engine) await HEAR[name](fields);
    else fields.frame?.close();
  } catch (e) {
    // Without an engine there is no call, and each later message would only say so again.
    if (name !== "Start" && !engine) return;
    tell("Trouble", { what: name, why: String(e?.stack ?? e) });
    if (name === "Start") tell("Closed");
  }
};
