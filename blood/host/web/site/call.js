// The call of the page: carries out what `app/base/call_fx.blood` asks for with the engine in
// calls/calls.js, which is only fetched for the first call.

// A test sets `gelabberSynthetic` before the page loads. Voice and pictures then come out of numbers,
// and no device of the machine is opened.
const synthetic = globalThis.gelabberSynthetic

import { pictures } from './pictures.js'

/** `tell` takes what the client should hear. */
export function calls(tell) {
  // `turn` counts the calls, so that nothing is heard of an old one.
  let call = null, turn = 0, wants = {}
  const seen = pictures(what => tell({ Call: { 0: what } }), synthetic)
  const PARTS = { microphone: 'Microphone', sound: 'Sound', encoder: 'Pictures', decoder: 'Pictures' }
  const told = {
    Joined: ({ seat }) => ({ seat }), Changed: ({ person }) => ({ person }), Gone: ({ seat }) => ({ seat }), Speaks: ({ seat, on }) => ({ seat, on }),
    Rights: rights => ({ rights }), Cleaning: cleaning => ({ cleaning }), Coded: ({ runs, declined, hardware_failed }) => ({ coded: { codec: runs?.codec ?? null, hardware: runs?.hardware ?? false, declined, hardware_failed } }),
    Broken: () => null, NeedsTicket: () => null, Returned: () => null, Ended: ({ why }) => ({ why }), Trouble: ({ what, why }) => ({ what: PARTS[what] ?? 'Engine', why: String(why) }),
  }

  async function leave() {
    const old = call
    turn++
    call = null
    seen.join(null)
    await old?.leave()
  }

  const orders = {
    async Join({ join, muted, deafened }) {
      leave()
      const mine = turn
      wants = { muted, deafened }
      const hear = (name, fields) => { if (mine === turn && !seen.heard(name, fields ?? {}) && told[name]) { const f = told[name](fields ?? {}); tell({ Call: { 0: f ? { [name]: f } : name } }) } }
      try {
        const { Call } = await import('/calls/calls.js')
        // `localhost` is ::1 first for WebTransport, which tries no second address, and the server listens on 127.0.0.1.
        const host = location.hostname === 'localhost' ? '127.0.0.1' : location.hostname
        const fresh = await Call.join({ join, host, onEvent: hear, synthetic })
        // The person may have left while the engine was loading.
        if (mine !== turn) return void fresh.leave()
        call = fresh
        seen.join(fresh)
        if (synthetic) {
          globalThis.gelabberCall = fresh
          // A steady tone is what every filter takes away.
          call.tune({ filter: 'System', system_filter: false, gate: 'Always', even_out: false })
        }
        call.set(wants)
        if (!synthetic) call.openSound({ microphone: {}, speaker: '' })
      } catch (e) {
        hear('Trouble', { what: 'engine', why: e.message })
        hear('Ended', { why: 'Lost' })
      }
    },
    Renew({ join }) { call?.renew(join) },
    Leave: leave,
    Set(now) { wants = now; call?.set(now) },
    ...seen.orders,
  }
  // Blood names a field without a name by its place.
  const order = ({ 0: order }) => {
    const [name] = typeof order === 'string' ? [order] : Object.keys(order)
    return orders[name](order[name] ?? {})
  }
  return { order, look: seen.look }
}
