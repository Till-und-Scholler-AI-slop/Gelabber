// The call of the page: carries out what `app/base/call_fx.blood` asks for with the engine in
// calls/calls.js, which is fetched when the browser has nothing else to do.

// A test sets `gelabberSynthetic` before the page loads. Voice and pictures then come out of numbers,
// and no device of the machine is opened.
const synthetic = globalThis.gelabberSynthetic
import { pictures } from './pictures.js'

// The parts of the engine may be slow to load, but a person does not wait for ever.
const LOADS_WITHIN = 60_000
const KINDS = { audioinput: 'Microphone', audiooutput: 'Speaker', videoinput: 'Camera' }
// Names for "whatever the system prefers" that some browsers put into the list.
const PREFERRED = new Set(['default', 'communications'])

const within = (promise, ms, why) => {
  let timer
  return Promise.race([promise, new Promise((_, no) => { timer = setTimeout(() => no(new Error(why)), ms) })]).finally(() => clearTimeout(timer))
}
const engine = () => within(import('/calls/calls.js'), LOADS_WITHIN, `the call engine did not load within ${LOADS_WITHIN} ms`).catch(e => { throw Object.assign(e, { how: 'Missing' }) })

async function plugged(ask) {
  if (synthetic) return { list: [{ kind: 'Microphone', key: 'synthetic', name: 'Synthetic', preferred: true }], named: true, speakers: false }
  const media = navigator.mediaDevices
  if (!media) return { list: [], named: true, speakers: false }
  let denied = false
  if (ask) await media.getUserMedia({ audio: true }).then((s) => s.getTracks().forEach((t) => t.stop())).catch(e => { denied = e.name === 'NotAllowedError' || e.name === 'SecurityError' })
  const all = await media.enumerateDevices()
  // "Default - Headset": the browser says behind the dash which one the system prefers.
  const favourites = all.filter((d) => d.deviceId === 'default').map((d) => ({ kind: d.kind, group: d.groupId }))
  const list = all.filter((d) => KINDS[d.kind] && !PREFERRED.has(d.deviceId)).map((d) => ({
    kind: KINDS[d.kind], key: d.deviceId, name: d.label, preferred: favourites.some((f) => f.kind === d.kind && f.group === d.groupId),
  }))
  return { list, named: list.every((d) => d.name), denied, speakers: 'setSinkId' in AudioContext.prototype }
}

/** What holds until the engine says something else. A client that takes the call over hears it again. */
function standing() {
  const now = new Map()
  const put = (key, what) => { now.delete(key); now.set(key, what) }
  const drop = begins => { for (const key of now.keys()) if (begins.some(b => key.startsWith(b))) now.delete(key) }
  // These hold as they were said last.
  const plain = new Set(['Rights', 'Cleaning', 'Coded', 'Unheard', 'LiveSilent', 'Blocked', 'Standing', 'Limits', 'Refused', 'Cameras', 'Ended'])
  return {
    clear: () => now.clear(),
    all: () => [...now.values()],
    note(what) {
      const name = typeof what === 'string' ? what : Object.keys(what)[0], { seat, person, on, source, what: part } = what[name] ?? {}
      if (name === 'Joined') { drop(['Broken', 'Died']); now.set(name, what) }
      // Nobody is heard any more.
      else if (name === 'Broken') { drop(['Speaks ']); put(name, what) }
      else if (name === 'Died') { drop(['Speaks ', 'Seen ']); put(name, what) }
      else if (name === 'Changed') { drop([`Speaks ${person.seat} `]); put(`Person ${person.seat} `, what) }
      else if (name === 'Gone') drop([`Person ${seat} `, `Speaks ${seat} `, `Seen ${seat} `])
      else if (name === 'Speaks') { drop([`Speaks ${seat} `]); if (on) put(`Speaks ${seat} `, what) }
      else if (name === 'Seen') { drop([`Seen ${seat} ${source}`]); if (on) put(`Seen ${seat} ${source}`, what) }
      else if (name === 'Trouble') put(`Trouble ${part}`, what)
      else if (name === 'Works') drop([`Trouble ${part}`])
      else if (plain.has(name)) put(name, what)
    },
  }
}

// How far to the side a voice can come from.
const ASIDE = 0.6
/**
 * From where the voices come: how far the middle of everybody's tile lies from that of the page. Their Live counts only
 * where they have no other tile. The same as `Desk.voices`.
 */
export function places() {
  const marks = [...document.querySelectorAll('main [data-voice]')].filter(el => el.dataset.voice), page = marks[0]?.closest('main').getBoundingClientRect(), out = new Map()
  for (const live of [false, true]) for (const el of marks) {
    const [what, ...seats] = el.dataset.voice.split(' ')
    if ((what === 'live') !== live) continue
    const { left, width } = el.getBoundingClientRect(), x = Math.max(-1, Math.min(1, (left + width / 2 - page.left) / page.width * 2 - 1)) * ASIDE
    for (const seat of seats) if (!out.has(seat)) out.set(seat, Math.round(x * 100) / 100)
  }
  return [...out].map(([seat, x]) => ({ seat: Number(seat), x }))
}

/** `tell` takes what the client should hear. */
export function calls(tell) {
  const stands = standing()
  // Whether a call is on its way, while its engine loads.
  let comes = false
  // `turn` counts the calls, so that nothing is heard of an old one.
  let call = null, turn = 0, wants = {}, setup = null, gauges = false
  // The engine without a call, for a test or a sound of the program.
  let lone = null, test = false
  let placed = '', soon = null
  // The page changes often, and nobody hears a tenth of a second. Without a stage everybody stays where they were.
  const listen = () => {
    if (!call || !setup?.settings.spatial) return
    soon ??= setTimeout(() => {
      soon = null
      const now = places(), said = JSON.stringify(now)
      if (!call || !now.length || said === placed) return
      placed = said
      call.place(now)
    }, 100)
  }
  addEventListener('resize', listen)
  // Also while no client is there to hear it.
  const heard = what => { stands.note(what); tell({ Call: { 0: what } }) }
  const seen = pictures(heard, synthetic)
  const PARTS = { microphone: 'Microphone', sound: 'Sound', encoder: 'Pictures', decoder: 'Pictures' }
  // A word without fields travels as its name alone.
  const say = (name, fields) => heard(fields ? { [name]: fields } : name)
  const told = {
    Joined: ({ seat }) => ({ seat }), Changed: ({ person }) => ({ person }), Gone: ({ seat }) => ({ seat }), Speaks: ({ seat, on }) => ({ seat, on }),
    Rights: rights => ({ rights }), Cleaning: cleaning => ({ cleaning }), Broken: () => null, Died: ({ why }) => ({ why }), NeedsTicket: () => null, Returned: () => null, Ended: ({ why }) => ({ why }), Unheard: ({ on }) => ({ on }),
    Health: health => ({ health }), Pictures: flows => ({ flows }), Limits: limits => ({ limits }), Coded: ({ runs, declined, hardware_failed }) => ({ coded: { codec: runs?.codec ?? null, hardware: runs?.hardware ?? false, declined, hardware_failed } }),
    Trouble: ({ what, how, why }) => ({ what: PARTS[what] ?? 'Engine', how: how ?? 'Broken', why: String(why) }),
    Works: ({ what }) => ({ what: PARTS[what] }), Blocked: ({ blocked }) => ({ on: blocked }),
    Gauge: ({ gauge, records, taped_ms, plays }) => ({ gauge: { ...gauge, records, taped_ms, plays } }),
  }

  function follow(c, { settings, voices, lives }) {
    c.wish({ Volumes: { voices, lives } })
    // A steady tone is what every filter takes away.
    c.tune(synthetic ? { ...settings, filter: 'System', system_filter: false, gate: 'Always', even_out: false } : settings)
  }
  const devices = ({ microphone, speaker }) => ({ microphone: { device: microphone }, speaker })

  // The browser asks in its own words before somebody closes the page of a call.
  const guard = e => { e.preventDefault(); e.returnValue = '' }
  const unguard = () => removeEventListener('beforeunload', guard)

  async function leave() {
    unguard()
    const old = call
    turn++
    call = null
    comes = false
    stands.clear()
    // Before anything is waited for: by then the pictures may belong to the next call.
    seen.join(null)
    // Its last sound ends first.
    if (old?.chimes) await within(new Promise((r) => { old.quiet = r }), 2000, '').catch(() => {})
    await old?.leave()
  }

  function shut() {
    const old = lone
    lone = null
    test = false
    old?.then((c) => c.leave()).catch(() => {})
  }

  // Opens the engine without a call once, whoever needs it.
  function alone() {
    if (lone) return lone
    const mine = lone = (async () => {
      const { Call } = await engine()
      return Call.join({ synthetic, onEvent: (name, fields) => {
        if (lone !== mine) return
        if (name === 'Blocked') {
          tell({ Hushed: { on: fields.blocked } })
          if (fields.blocked) addEventListener('pointerdown', () => c.startSound(), { once: true, capture: true })
        }
        if (name === 'Quiet' && !test) return shut()
        if (told[name] && test) say(name, told[name](fields ?? {}))
      } })
    })()
    // The next one tries again.
    mine.catch(() => { if (lone === mine) lone = null })
    return mine
  }

  // `show` gives the pictures of the page to the call.
  async function begin({ join, muted, deafened, setup: how }, show) {
    addEventListener('beforeunload', guard)
    const mine = turn
    comes = true
    wants = { muted, deafened }
    setup = how
    let fresh
    const hear = (name, fields) => {
      if (name === 'Quiet' && fresh) { fresh.chimes = false; fresh.quiet?.() }
      if (mine === turn && !seen.heard(name, fields ?? {}) && told[name]) say(name, told[name](fields ?? {}))
    }
    try {
      const { Call } = await engine()
      // `localhost` is ::1 first for WebTransport, which tries no second address, and the server listens on 127.0.0.1.
      const host = location.hostname === 'localhost' ? '127.0.0.1' : location.hostname
      fresh = await Call.join({ join, host, onEvent: hear, synthetic })
      // The person may have left while the engine was loading.
      if (mine !== turn) return void fresh.leave()
      call = fresh
      show(fresh)
      if (synthetic) globalThis.gelabberCall = fresh
      call.set(wants)
      follow(call, setup)
      placed = ''
      listen()
      call.gauge(gauges)
      if (!synthetic) call.openSound(devices(setup))
    } catch (e) {
      if (mine === turn) comes = false
      hear('Trouble', { what: 'engine', how: e.how, why: e.message })
      hear('Ended', { why: 'Lost' })
    }
  }

  const orders = {
    Join: (o) => {
      shut()
      leave()
      return begin(o, next => seen.join(next))
    },
    Revive: (o) => {
      turn++
      call?.drop()
      call = null
      return begin(o, next => seen.revive(next))
    },
    Renew({ join }) { call?.renew(join) },
    Resume() {
      gauges = false
      call?.gauge(false)
      // The key may have come up while nobody listened.
      call?.talk(false)
      for (const what of stands.all()) tell({ Call: { 0: what } })
      seen.resume()
    },
    Leave: leave,
    Set(now) { wants = now; call?.set(now) },
    async Tune({ setup: how, reopen }) {
      setup = how
      listen()
      const c = call ?? (test ? await lone : null)
      if (!c) return
      follow(c, how)
      if (reopen && !synthetic) c.openSound(devices(how))
    },
    Talk: ({ down }) => call?.talk(down),
    async Chime({ cue, percent }) {
      let c = call
      if (!c) {
        // A sound of the program is not worth a word when it cannot be played.
        try { c = await alone() } catch { return }
        if (!test && !c.sound && !synthetic) await c.openSound({ microphone: null, speaker: setup?.speaker ?? '' })
      }
      c.chimes = true
      c.chime(cue, percent)
    },
    RetryFilter: () => (call ?? null)?.retryFilter(),
    StartSound: () => call?.startSound(),
    Devices: async ({ ask }) => say('Devices', { devices: await plugged(ask) }),
    async Test({ on, setup: how }) {
      setup = how
      gauges = on
      if (call) return call.gauge(on)
      if (!on) return shut()
      test = true
      try {
        const c = await alone()
        if (!test) return
        follow(c, how)
        c.gauge(true)
        if (!synthetic) await c.openSound(devices(how))
      } catch (e) { say('Trouble', { what: 'Engine', how: 'Broken', why: e.message }) }
    },
    Record: async ({ on }) => (call ?? await lone)?.record(on),
    Replay: async ({ clean }) => (call ?? await lone)?.replay(clean),
    ForgetTape: async () => (call ?? await lone)?.forgetTape(),
    ...seen.orders,
  }
  // Blood names a field without a name by its place.
  const order = ({ 0: order }) => {
    const [name] = typeof order === 'string' ? [order] : Object.keys(order)
    return orders[name](order[name] ?? {})
  }
  /** `runs` says whether somebody would lose a call with this page. */
  // What cannot be loaded now is loaded, or missed, when somebody joins.
  const prepare = () => engine().then(e => e.prepare?.()).catch(() => {})
  return { order, unguard, prepare, look: els => { seen.look(els); listen() }, runs: () => !!call || comes }
}
