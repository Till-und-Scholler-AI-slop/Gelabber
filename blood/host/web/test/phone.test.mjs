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

/** The page of a call in which the microphone only sends while a button is held. */
async function withKey(page) {
  await scene(page, 'call', true)
  await control(page, 'Alle Audioeinstellungen').click()
  await page.getByRole('radio', { name: 'Push-to-Talk' }).click()
  await control(page, 'Zurück').click()
  await page.getByRole('button', { name: /^Anruf anzeigen/ }).click()
  if (await control(page, 'Mikrofon einschalten').isVisible()) await control(page, 'Mikrofon einschalten').click()
  const talks = control(page, 'Zum Sprechen gedrückt halten')
  await talks.waitFor()
  return talks
}

everywhere((it, engine) => {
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

  it('APP-045 a finger held on a server, a channel, a message or a person opens its menu as a sheet, and one that moves does not', { width: 390, touch: true }, async page => {
    /** A finger comes down, moves by `drift` pixels, and is lifted after `ms`. */
    const rest = (where, ms, drift = 0) => where.evaluate(async (e, [ms, drift]) => {
      const b = e.getBoundingClientRect(), at = { bubbles: true, cancelable: true, pointerType: 'touch', clientX: b.x + Math.min(60, b.width / 2), clientY: b.y + b.height / 2 }
      e.dispatchEvent(new PointerEvent('pointerdown', at))
      e.dispatchEvent(new PointerEvent('pointermove', { ...at, clientY: at.clientY + drift }))
      await new Promise(r => setTimeout(r, ms))
      e.dispatchEvent(new PointerEvent('pointerup', { ...at, clientY: at.clientY + drift }))
    }, [ms, drift])
    const menu = page.getByRole('menu')
    const opens = async (where, row) => {
      await where.waitFor()
      await rest(where, 300)
      await rest(where, 600, 14)
      assert.equal(await menu.count(), 0)
      await rest(where, 600, 6)
      await page.getByRole('menuitem', { name: row }).first().waitFor()
      const box = await menu.boundingBox()
      assert.equal(box.width, 390)
      assert.ok(Math.abs(box.y + box.height - 800) < 5)
      // The browser's own menu stays away from bars and lists.
      assert.equal(await where.evaluate(e => { const c = new PointerEvent('contextmenu', { bubbles: true, cancelable: true, pointerType: 'touch' }); e.dispatchEvent(c); return c.defaultPrevented }), true)
      await page.keyboard.press('Escape')
      await page.waitForFunction(() => !document.querySelector('[role=menu]'))
      // A finger does not get there before the page listens to it again.
      await page.waitForFunction(at => Date.now() > at, Date.now() + 450)
    }
    await scene(page, 'talk', true)
    await opens(page.locator('article').last(), /Antworten/)
    await page.goBack()
    await lists(page).waitFor()
    await opens(lists(page), /Link zum Kanal/)
    await opens(page.getByRole('button', { name: /^Sofa/ }).first(), /verlassen|gelesen/)
    await lists(page).click()
    await page.getByRole('button', { name: /Mitglieder/ }).first().click()
    await opens(page.getByRole('button', { name: /Mira Lang/ }).last(), /Profil/)
  })

  it('a phone that is turned in a call and back has its own layout all along, also after something was too wide', { width: 390, touch: true }, async page => {
    await scene(page, 'call', true)
    const lists = page.getByRole('navigation', { name: 'Kanäle' })
    await lists.waitFor({ state: 'hidden' })
    await page.setViewportSize({ width: 844, height: 390 })
    assert.equal(await lists.isVisible(), false)
    // A phone zooms out until all of it fits, and counts the points of the small picture from then on.
    await page.locator('main').evaluate(el => { el.style.minWidth = '1100px' })
    await page.setViewportSize({ width: 390, height: 844 })
    await page.locator('main').evaluate(el => { el.style.minWidth = '' })
    await control(page, 'Verlassen').click({ trial: true })
    assert.equal(await lists.isVisible(), false)
  })

  it('a tablet that is turned gets the lists beside the page', { width: 800, height: 1180, touch: true }, async page => {
    await scene(page, 'call', true)
    await page.setViewportSize({ width: 1180, height: 800 })
    await page.getByRole('navigation', { name: 'Kanäle' }).waitFor()
  })

  it('the name of the channel stands whole over the call it is in', { width: 390, touch: true }, async page => {
    await scene(page, 'call', true)
    assert.deepEqual(await page.locator('.bar-heading > .bar-name').evaluate(el => [el.scrollWidth <= el.clientWidth, [...el.querySelectorAll('*')].every(x => x.scrollWidth <= x.clientWidth + 1)]), [true, true])
  })

  it('VOX-032 with a button to hold, all controls of the call stay in the window, upright and sideways', { width: 390, touch: true }, async page => {
    await withKey(page)
    for (const [width, height] of [[390, 844], [320, 568], [844, 390], [640, 360]]) {
      await page.setViewportSize({ width, height })
      const boxes = await page.locator('.call-sheet button').evaluateAll(all => all.map(el => { const r = el.getBoundingClientRect(); return [r.left, r.top, r.right, r.bottom].map(Math.round) }))
      assert.equal(boxes.length, 6)
      for (const [i, [left, top, right, bottom]] of boxes.entries()) {
        assert.ok(left >= 0 && top >= 0 && right <= width && bottom <= height, `button ${i} at ${width}×${height}: ${boxes[i]}`)
        assert.ok(right - left >= 44 && bottom - top >= 44, `button ${i} at ${width}×${height} is large enough for a thumb`)
        for (const other of boxes.slice(i + 1)) assert.ok(other[0] >= right || other[1] >= bottom, `button ${i} at ${width}×${height} lies on another`)
      }
    }
  })

  // Only Chromium takes real fingers from outside, and only a real one makes the browser scroll instead.
  if (engine === 'chromium') it('VOX-032 a finger that wanders while it holds the button goes on talking', { width: 390, touch: true }, async page => {
    const talks = await withKey(page), box = await talks.boundingBox()
    const cdp = await page.context().newCDPSession(page), x = box.x + box.width / 2, y = box.y + box.height / 2
    const finger = (type, ...touchPoints) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints })
    await finger('touchStart', { x, y })
    await control(page, 'Du sprichst').waitFor()
    for (let i = 1; i <= 8; i++) await finger('touchMove', { x: x + i, y: y - 8 * i })
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
    assert.equal(await control(page, 'Du sprichst').isVisible(), true)
    await finger('touchEnd')
    await talks.waitFor()
  })
})
