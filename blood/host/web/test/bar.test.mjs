// The bar of servers and the list of channels: what lies out of sight there, and the words beside a tile.
import assert from 'node:assert/strict'
import { control, everywhere, focused, scene } from './site.mjs'

const bar = page => page.getByRole('navigation', { name: 'Server', exact: true })
const rooms = page => page.getByRole('navigation', { name: 'Kanäle' })
const inside = (page, name, frame) => page.evaluate(([name, frame]) => {
  const el = [...document.querySelectorAll('button')].find(b => (b.ariaLabel ?? b.textContent) === name), box = document.querySelector(frame).getBoundingClientRect(), b = el.getBoundingClientRect()
  return b.top >= box.top && b.bottom <= box.bottom
}, [name, frame])

everywhere(it => {
  it('APP-058 a button at the end of the bar leads to the mention that is out of sight there', {}, async page => {
    await scene(page, 'bar')
    const down = bar(page).locator('.edge-down'), up = bar(page).locator('.edge-up'), far = 'Verein 13, 1 ungelesene Benachrichtigung'
    await down.waitFor()
    assert.equal(await up.isVisible(), false)
    assert.equal(await inside(page, far, '.rail'), false)
    await down.click()
    await up.waitFor()
    assert.equal(await inside(page, far, '.rail'), true)
    assert.equal(await focused(page), far)
    assert.equal(await down.isVisible(), false)
    // Up there are a mention and somebody live. The nearer one comes first.
    await up.click()
    assert.match(await focused(page), /^Garten/)
  })

  it('APP-068 a bar at the end of the channels says mentions first and then messages, and leads to them', {}, async page => {
    await scene(page, 'bar')
    const calls = page.locator('.rooms-frame .edge-down', { hasText: 'Erwähnungen' }), news = page.locator('.rooms-frame .edge-down', { hasText: 'Neue Nachrichten' })
    await calls.waitFor()
    assert.equal(await news.isVisible(), false)
    await calls.click()
    assert.equal(await focused(page), 'thema-23, 1 ungelesene Benachrichtigung')
    assert.equal(await calls.isVisible(), false)
    await rooms(page).evaluate(nav => { nav.scrollTop = nav.scrollHeight })
    await page.locator('.rooms-frame .edge-up').first().waitFor({ state: 'attached' })
    await rooms(page).evaluate(nav => { nav.scrollTop = 0 })
    await calls.waitFor()
  })

  it('APP-041 a long name of a channel ends before the buttons beside it, at any width', {}, async page => {
    await scene(page, 'talk')
    await control(page, 'fotos-vom-letzten-ausflug-ans-meer').click()
    const name = page.locator('.bar-heading > .bar-name')
    await name.getByText('fotos-vom').waitFor()
    for (const width of [1280, 760, 390, 320]) {
      await page.setViewportSize({ width, height: 700 })
      const [end, next] = await name.evaluate(el => [el.getBoundingClientRect().right, el.parentElement.nextElementSibling.getBoundingClientRect().left])
      assert.ok(end <= next, `at ${width} the name ends at ${end}, the next one begins at ${next}`)
    }
  })

  it('APP-056 the words beside a tile come after 200 milliseconds, and beside the next one at once', {}, async page => {
    await scene(page, 'bar')
    const tip = page.locator('#tip')
    // Stopped, or the time that a busy computer needs would count too.
    await page.clock.install()
    await page.clock.pauseAt(await page.evaluate(() => Date.now()) + 1000)
    await control(page, 'Sofa, 1 ungelesene Benachrichtigung, 1 Beitrittsanfrage').hover()
    await page.clock.runFor(150)
    assert.equal(await tip.isVisible(), false)
    await page.clock.runFor(60)
    assert.match(await tip.innerText(), /^Sofa\s+Wohnzimmer: Ada, Till/)
    await control(page, 'Chor').hover()
    await page.clock.runFor(1)
    assert.match(await tip.innerText(), /^Chor/)
  })
})
