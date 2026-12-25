// How many pictures wait in an encoder, with an encoder out of numbers.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { now } from '../../../media/web/js/engine.js'
import { Coder, asSeen } from '../../../media/web/js/pictures.js'

/** An encoder that needs `takes` ms for a picture and leaves out those that `skips` names. As in Chrome, the five it has begun are not in its queue. */
const encoder = (takes, skips = () => false) => class {
  constructor({ output }) { Object.assign(this, { state: 'unconfigured', output, all: [], n: 0 }) }
  get encodeQueueSize() { return Math.max(0, this.all.length - 5) }
  configure() { this.state = 'configured' }
  close() { this.state = 'closed'; clearTimeout(this.timer) }
  encode({ timestamp }) { this.all.push(timestamp); if (this.all.length === 1) this.work() }
  work() {
    this.timer = setTimeout(() => {
      const timestamp = this.all.shift()
      if (this.all.length) this.work()
      if (!skips(this.n++)) this.output({ timestamp, type: 'key', byteLength: 0, copyTo() {} })
    }, takes)
  }
}

/** Codes `fps` pictures a second for `ms` and tells how old each was when it came out, in ms. */
async function ages(kind, fps, ms) {
  globalThis.VideoEncoder = kind
  globalThis.VideoFrame = class { constructor(_, { timestamp }) { this.timestamp = timestamp } close() {} }
  const out = [], coder = new Coder('Live', (slot, codec, key, spare, taken) => out.push((now() - taken) / 1000), () => assert.fail('given up'), () => {})
  coder.code({ width: 1920, height: 1080, fps, bits: 1e6, spares: false, coder: { codec: 'Vp8', hardware: false } })
  const timer = setInterval(() => coder.push({}, now()), 1000 / fps)
  await new Promise(ok => setTimeout(ok, ms))
  clearInterval(timer)
  coder.shut()
  return out
}

test('a computer that codes too slowly shows fewer pictures, but does not fall behind', async () => {
  const out = await ages(encoder(120), 30, 2500)
  assert.ok(out.length >= 10, `${out.length} pictures`)
  assert.ok(Math.max(...out.slice(4)) < 350, `up to ${Math.max(...out.slice(4))} ms old`)
})

test('an encoder that leaves out a picture without a word goes on', async () => {
  const out = await ages(encoder(100, n => n === 3), 30, 2500)
  assert.ok(out.length >= 10, `${out.length} pictures`)
})
test('the figures of a received picture say the size that came, not the one that was meant', () => {
  const flows = [{ stream: 'LiveSmall', seat: 3, width: 640, height: 360, bits: 9 }, { stream: 'Live', seat: 0, width: 1920, height: 1080 }, { stream: 'Voice', seat: 3 }, { stream: 'Camera', seat: 4, width: 640, height: 360 }]
  const seen = asSeen(flows, (seat, source) => `${seat} ${source}` === '3 Live' ? { width: 480, height: 270 } : null)
  assert.deepEqual(seen, [{ ...flows[0], width: 480, height: 270 }, ...flows.slice(1)])
})
