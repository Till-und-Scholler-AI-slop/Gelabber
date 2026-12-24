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
  if (ask) await media.getUserMedia({ audio: true }).then((s) => s.getTracks().forEach((t) => t.stop())).catch(() => {})
  const all = await media.enumerateDevices()
  // "Default - Headset": the browser says behind the dash which one the system prefers.
  const favourites = all.filter((d) => d.deviceId === 'default').map((d) => ({ kind: d.kind, group: d.groupId }))
  const list = all.filter((d) => KINDS[d.kind] && !PREFERRED.has(d.deviceId)).map((d) => ({
    kind: KINDS[d.kind], key: d.deviceId, name: d.label, preferred: favourites.some((f) => f.kind === d.kind && f.group === d.groupId),
  }))
  return { list, named: list.every((d) => d.name), speakers: 'setSinkId' in AudioContext.prototype }
}

/** `tell` takes what the client should hear. */
export function calls(tell) {
  // `turn` counts the calls, so that nothing is heard of an old one.
  let call = null, turn = 0, wants = {}, setup = null, gauges = false
  // The engine without a call, for a test or a sound of the program.
  let lone = null, test = false
  const seen = pictures(what => tell({ Call: { 0: what } }), synthetic)
  const PARTS = { microphone: 'Microphone', sound: 'Sound', encoder: 'Pictures', decoder: 'Pictures' }
  // A word without fields travels as its name alone.
  const say = (name, fields) => tell({ Call: { 0: fields ? { [name]: fields } : name } })
  const told = {
    Joined: ({ seat }) => ({ seat }), Changed: ({ person }) => ({ person }), Gone: ({ seat }) => ({ seat }), Speaks: ({ seat, on }) => ({ seat, on }),
    Rights: rights => ({ rights }), Cleaning: cleaning => ({ cleaning }), Broken: () => null, NeedsTicket: () => null, Returned: () => null, Ended: ({ why }) => ({ why }), Unheard: ({ on }) => ({ on }),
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
    // Its last sound ends first.
    if (old?.chimes) await within(new Promise((r) => { old.quiet = r }), 2000, '').catch(() => {})
    seen.join(null)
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

  const orders = {
    async Join({ join, muted, deafened, setup: how }) {
      shut()
      leave()
      addEventListener('beforeunload', guard)
      const mine = turn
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
        seen.join(fresh)
        if (synthetic) globalThis.gelabberCall = fresh
        call.set(wants)
        follow(call, setup)
        call.gauge(gauges)
        if (!synthetic) call.openSound(devices(setup))
      } catch (e) {
        hear('Trouble', { what: 'engine', how: e.how, why: e.message })
        hear('Ended', { why: 'Lost' })
      }
    },
    Renew({ join }) { call?.renew(join) },
    Leave: leave,
    Set(now) { wants = now; call?.set(now) },
    async Tune({ setup: how, reopen }) {
      setup = how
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
  return { order, unguard, prepare, look: seen.look, runs: () => !!call }
}
