// The frame on a phone: the page over the lists, moved by a finger and by the browser's back button.
import assert from 'node:assert/strict'
import { control, everywhere, ORIGIN, scene, serve } from './site.mjs'

/** A finger that moves from `from` by `[x, y]` over whatever lies under it. */
const move = (page, from, by) => page.evaluate(([[fx, fy], [x, y]]) => {
  const el = document.elementFromPoint(fx, fy)
  const say = (type, x, y) => {
    const e = new Event(type, { bubbles: true, cancelable: true }), t = { clientX: x, clientY: y }
    e.touches = type === 'touchend' ? [] : [t]
    e.changedTouches = [t]
    el.dispatchEvent(e)
  }
  say('touchstart', fx, fy); say('touchmove', fx + x / 2, fy + y / 2); say('touchmove', fx + x, fy + y); say('touchend', fx + x, fy + y)
}, [from, by])

const lists = page => control(page, 'pläne')
const talk = page => page.getByRole('textbox', { name: 'Nachricht an #allgemein' })

/** The page believes that it runs on an iPad, as an app or in a tab of Safari. */
const apple = (page, app) => page.addInitScript(app => {
  for (const [name, value] of [['platform', 'MacIntel'], ['maxTouchPoints', 5], ['standalone', app]]) Object.defineProperty(navigator, name, { value, configurable: true })
}, app)

everywhere(it => {
  it('APP-044 a finger from the left edge uncovers the lists, and one to the left brings the page back', { width: 390, touch: true }, async page => {
    await apple(page, true)
    await scene(page, 'talk', true)
    await talk(page).waitFor()
    for (const [from, by] of [[[21, 400], [200, 0]], [[10, 400], [60, 0]], [[10, 400], [100, 110]]]) {
      await move(page, from, by)
      assert.equal(await lists(page).count(), 0, `${from} ${by}`)
    }
    await move(page, [20, 400], [61, 40])
    await lists(page).waitFor()
    assert.equal(await talk(page).count(), 0)
    await move(page, [300, 400], [-60, 0])
    assert.equal(await lists(page).count(), 1)
    await move(page, [300, 400], [-61, 10])
    await talk(page).waitFor()
    // There the edge leads back in the history of the browser.
    await apple(page, false)
    await scene(page, 'talk', true)
    await move(page, [10, 400], [200, 0])
    assert.equal(await lists(page).count(), 0)
  })

  it('back in the browser uncovers the lists', { width: 390, touch: true }, async page => {
    await serve(page)
    await page.goto(ORIGIN)
    await control(page, 'E-Mail-Adresse').fill('rafi@example.test')
    await control(page, 'Passwort').fill('correct horse')
    await page.keyboard.press('Enter')
    page.problems = []
    await control(page, 'allgemein').click()
    await talk(page).waitFor()
    await page.goBack()
    await lists(page).waitFor()
    assert.equal(await talk(page).count(), 0)
  })

  it('a finger that stays on a bar or a list never opens the menu of the browser', { width: 390, touch: true }, async page => {
    await scene(page, 'talk', true)
    const kept = on => page.locator(on).first().evaluate(e => !e.dispatchEvent(new PointerEvent('contextmenu', { bubbles: true, cancelable: true, pointerType: 'touch' })))
    assert.equal(await kept('.bar'), true)
    await move(page, [5, 400], [100, 0])
    await lists(page).waitFor()
    for (const on of ['.rail', '.lists-phone']) assert.equal(await kept(on), true, on)
    for (const on of ['.rail', '.lists-phone']) assert.equal(await page.locator(on).evaluate(e => getComputedStyle(e).userSelect || getComputedStyle(e).webkitUserSelect), 'none', on)
  })
})
