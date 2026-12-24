// Which codecs a browser offers the call, with a browser out of answers.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { gear } from '../../../media/web/js/pictures.js'

/// `decodes` is what the browser says of a large picture in AV1.
const offers = async decodes => {
  const asked = []
  globalThis.VideoDecoder = { isConfigSupported: async () => ({ supported: true }) }
  Object.defineProperty(globalThis, 'navigator', { configurable: true, value: { mediaCapabilities: { decodingInfo: async a => { asked.push(a.video); return decodes() } } } })
  return { shows: (await gear()).shows, asked }
}

test('VOX-174 AV1 is offered only where a Live in 2160p plays smoothly', async () => {
  const good = await offers(() => ({ supported: true, smooth: true }))
  assert.ok(good.shows.includes('Av1'))
  assert.deepEqual(good.asked.map(v => [v.height, v.framerate, v.bitrate]), [[2160, 30, 20_000_000]])
  for (const bad of [() => ({ supported: true, smooth: false }), () => ({ supported: false, smooth: true }), () => { throw new TypeError() }]) {
    const { shows } = await offers(bad)
    assert.ok(!shows.includes('Av1') && shows.includes('H264') && shows.includes('Vp8'))
  }
})
