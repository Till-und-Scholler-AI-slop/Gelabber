// What a call does when its engine breaks in the middle of it, with an engine that breaks by itself.
import assert from 'node:assert/strict'
import { after, before, test } from 'node:test'
import { launch, open, ORIGIN } from './site.mjs'

/** An engine in WebAssembly that is well for `turns` looks at the clock and then runs into an `unreachable`. */
function breaks(turns) {
  const I32 = 0x7f, I64 = 0x7e, F64 = 0x7c, END = 0x0b
  const vec = items => [items.length, ...items.flat()]
  const part = (id, bytes) => [id, ...(bytes.length < 128 ? [bytes.length] : [bytes.length & 127 | 128, bytes.length >> 7]), ...bytes]
  const zero = [0x41, 0], one = [0x42, 1]
  const all = {
    blood_alloc: [[I32, I32], [I32], [0x41, 128, 8]], blood_free: [[I32, I32], [], []],
    call_open: [[I32, I32, F64], [I64], one], call_close: [[I64], [], []], call_wish: [[I64, I32, I32, F64], [I32], zero], call_state: [[I64, I32, I32], [I32], zero],
    // One turn less; at the last one it is over.
    call_on_time: [[I64, F64], [I32], [0x23, 0, 0x41, 1, 0x6b, 0x24, 0, 0x23, 0, 0x45, 0x04, 0x40, 0x00, END, ...zero]],
  }
  const list = Object.entries(all), name = s => vec([...Buffer.from(s)].map(b => [b]))
  return Buffer.from([
    0, 0x61, 0x73, 0x6d, 1, 0, 0, 0,
    ...part(1, vec(list.map(([, [takes, gives]]) => [0x60, ...vec(takes.map(t => [t])), ...vec(gives.map(t => [t]))]))),
    ...part(3, vec(list.map((_, i) => [i]))), ...part(5, vec([[0, 4]])), ...part(6, vec([[I32, 1, 0x41, turns, END]])),
    ...part(7, vec([[...name('memory'), 2, 0], ...list.map(([n], i) => [...name(n), 0, i])])),
    ...part(10, vec(list.map(([, [, , code]]) => [code.length + 2, 0, ...code, END]))),
  ])
}

let browser
before(async () => { browser = await launch(process.env.BROWSERS?.split(',')[0] ?? 'chromium') })
after(() => browser?.close())

test('a call whose engine breaks says that it is lost, instead of going on without a sound', async () => {
  const page = await open(browser)
  await page.route('**/calls/calls.wasm', r => r.fulfill({ contentType: 'application/wasm', body: breaks(40) }))
  await page.goto(`${ORIGIN}/calls/link.js`)
  const heard = await page.evaluate(async () => {
    const { Call } = await import('/calls/calls.js')
    const heard = []
    const call = await Call.join({ join: { ticket: 't', udp: 9, hashes: [] }, onEvent: (name, f) => heard.push([name, f]) })
    // It runs well at first.
    await call.state()
    await Promise.race([call.closed, new Promise(ok => setTimeout(ok, 5000))])
    return heard
  })
  const names = heard.map(([name]) => name)
  assert.ok(names.includes('Closed'), `the call goes on: ${JSON.stringify(heard)}`)
  assert.deepEqual(heard.filter(([name]) => name === 'Ended'), [['Ended', { why: 'Lost' }]])
  assert.match(heard.find(([name, f]) => name === 'Trouble' && f.what === 'engine')?.[1].why ?? '', /unreachable/i)
  await page.context().close()
})
