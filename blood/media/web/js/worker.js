// The thread of a call: engine, connections, codecs and tiles. Timers of a worker go on when the
// page is in the background, and a busy page does not make a voice stutter.
import { Engine, now } from "./engine.js";
import { openWebTransport, openWebSocket } from "./link.js";
import { Coder, Source, Tile, asSeen, gear } from "./pictures.js";

const TURN = 5;
let engine, join, home, url, wsUrl, forced = false, blocked = false, away = false, over = false, timer = 0;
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

// For what is found out while an act is done: the engine's memory still holds the acts after it.
const soon = (ask) => queueMicrotask(() => { if (engine) obey(ask()); });

// Whether anything is there at all. Chromium makes every next WebTransport wait longer after some
// that failed, so that a call would come back over WebSocket for no other reason.
async function answers() {
  const r = await fetch(import.meta.url, { method: "HEAD", cache: "no-store", signal: AbortSignal.timeout(5000) });
  if (!r.ok) throw new Error(`the server answers ${r.status}`);
}

async function connect(lane) {
  const mine = { ready: false, dead: false };
  links[lane] = mine;
  const events = {
    url, wsUrl, hashes: join.hashes,
    onObject: (object) => { if (links[lane] === mine) obey(engine.receive(lane, object)); },
    onClose: () => { if (links[lane] === mine) { links[lane] = null; away = true; obey(engine.down(lane)); } },
  };
  let link;
  try {
    if (away) await answers();
    if (links[lane] !== mine) return;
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
    away = true;
    return events.onClose();
  }
  if (links[lane] !== mine) return void link.close();
  mine.link = link;
  away = false;
  tell("Way", { lane, kind: link.kind });
  obey(engine.wish({ Way: { way: link.kind === "webtransport" ? "Udp" : "Web" } }));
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
  Code({ slot, ...size }) {
    if (!coders.has(slot)) coders.set(slot, new Coder(slot, (...picture) => { if (coders.has(slot)) obey(engine.picture(...picture)); }, (coder) => soon(() => engine.wish({ CannotCode: { coder } })), (why) => tell("Trouble", { what: "encoder", why })));
    coders.get(slot).code(size);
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
    // What carries nothing is only its name.
    const [name, fields] = typeof event === "string" ? [event, {}] : Object.entries(event)[0];
    if (name === "Ended") end();
    // The next one with this number brings a canvas of their own.
    if (name === "Gone") for (const source of ["Camera", "Live"]) { tiles.get(`${fields.seat} ${source}`)?.shut(); tiles.delete(`${fields.seat} ${source}`); }
    // The server has ended what is not allowed any more; the devices have to go dark too.
    if (name === "Rights") { const r = fields[0]; if (!r.camera) dark("Camera"); if (!r.live) dark("Live"); }
    const size = (seat, source) => tiles.get(`${seat} ${source}`)?.size;
    if (name === "Pictures") fields[0] = asSeen(fields[0], size);
    if (name === "Health") fields[0].hears = asSeen(fields[0].hears ?? [], size);
    tell(name, ["Rights", "Cleaning", "Coded", "Health", "Pictures", "Limits"].includes(name) ? fields[0] : fields);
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
  if (!tiles.has(key)) tiles.set(key, new Tile(() => soon(() => engine.broke(seat, source)), (codec) => soon(() => engine.wish({ CannotShow: { codec } })), (why) => tell("Trouble", { what: "decoder", why }), () => tell("Seen", { seat, source }), synthetic && ((frame, taken, at) => synthetic.saw(seat, source, frame, taken, at))));
  return tiles.get(key);
}

function drop(source) {
  sources[source]?.close();
  sources[source] = null;
}

// Ends a source that the page still takes for running. When the page itself ends or replaces one, it must not hear
// of it: by then it may already hold the next.
function dark(source) {
  if (sources[source]) tell("Dark", { source });
  drop(source);
}

function end() {
  over = true;
  dark("Camera");
  dark("Live");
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

// Nobody would hear anything any more, and the page would show a call that goes on.
function broke(e) {
  if (!engine) return;
  engine.call = 0n;
  for (const lane of ["Main", "Sound"]) { links[lane]?.link?.close(); links[lane] = null; }
  // Without a word: the page goes on with its camera and its Live in the next call.
  drop("Camera");
  drop("Live");
  // Only Chromium's stack begins with the message.
  tell("Died", { why: `${e}\n${e.stack}` });
  finish();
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

// Calls may have an address of their own.
const urlOf = (j) => `https://${j.host || home}:${j.udp}/media`;

const HEAR = {
  async Start({ module, join: j, host, ws, detour, synthetic: how }) {
    join = j;
    home = host;
    url = join && urlOf(join);
    wsUrl = ws;
    blocked = forced = Boolean(detour);
    engine = await Engine.load(module, broke);
    if (how) synthetic = (await import("./synthetic.js")).pretend(how, { engine, obey, pictures, tell });
    obey(join ? engine.open(join.ticket) : engine.alone());
    timer = setInterval(turn, TURN);
    const can = await gear();
    // A test takes a codec of its choice.
    if (how?.codec) can.codes = can.codes.filter((c) => c.codec === how.codec);
    if (engine) obey(engine.wish({ Gear: { gear: can } }));
  },
  Wish({ wish }) {
    if (wish.Share && !wish.Share.width) drop(wish.Share.source);
    obey(engine.wish(wish));
  },
  // The same call with another seat; see `Engine.renew`.
  Renew({ join: j }) {
    join = j;
    // The old hashes did not fit the new server, which says nothing about UDP.
    blocked = forced;
    url = urlOf(join);
    obey(engine.wish({ Renew: { ticket: join.ticket } }));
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
  // Pictures that an effect has drawn come through `port`.
  Pictures({ source, stream, track, port }) {
    drop(source);
    const s = (sources[source] = new Source());
    if (port) {
      s.stop = () => port.close();
      port.onmessage = ({ data }) => (sources[source] === s ? pictures(source, data) : data.close());
      return;
    }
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
