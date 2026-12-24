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
})
