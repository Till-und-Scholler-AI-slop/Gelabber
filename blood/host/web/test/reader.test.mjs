// Keyboard and screen reader: the ways through the page, and what is said aloud.
import assert from 'node:assert/strict'
import { control, everywhere, focused, ORIGIN, scene, serve } from './site.mjs'

async function enter(page) {
  await serve(page)
  await page.goto(ORIGIN)
  await control(page, 'E-Mail-Adresse').fill('rafi@example.test')
  await control(page, 'Passwort').fill('correct horse')
  await page.keyboard.press('Enter')
  page.problems = []
}

everywhere((it, engine) => {
  it('APP-315 the first stop leads over the lists to the page, each list is one stop, and the focus is seen', {}, async page => {
    await enter(page)
    await control(page, 'allgemein').waitFor()
    await page.evaluate(() => document.activeElement.blur())
    // On a Mac Safari goes to buttons only with Option.
    const tab = engine === 'webkit' ? 'Alt+Tab' : 'Tab'
    const skip = page.getByRole('button', { name: 'Zum Inhalt springen' })
    await skip.evaluate(e => e.focus())
    assert.notEqual(await skip.evaluate(e => getComputedStyle(e).clipPath), 'inset(50%)')
    const stops = []
    for (let i = 0; i < 12; i++) {
      await page.keyboard.press(tab)
      stops.push(await page.evaluate(() => { const e = document.activeElement; return e.closest('nav,[role=feed],aside')?.getAttribute('aria-label') ?? '' }))
      if (i < 2) assert.notEqual(await page.evaluate(() => { const s = getComputedStyle(document.activeElement); return s.outlineStyle === 'none' && s.boxShadow === 'none' ? 'none' : 'ring' }), 'none')
    }
    for (const list of ['Server', 'Kanäle']) assert.equal(stops.filter(s => s === list).length, 1, `${list} in ${stops}`)
    await skip.evaluate(e => e.focus())
    await page.keyboard.press('Enter')
    assert.equal(await page.evaluate(() => document.activeElement.tagName), 'MAIN')
  })

  // Firefox and WebKit cannot pretend it.
  if (engine === 'chromium') it('the focus is seen where the system paints with a few colours of its own', {}, async page => {
    await page.emulateMedia({ forcedColors: 'active' })
    const seen = () => page.evaluate(() => { const s = getComputedStyle(document.activeElement); return s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) > 0 })
    await scene(page, 'talk')
    for (const where of ['[role=separator]', 'main textarea', '[role=feed]', 'nav button']) {
      await page.locator(where).first().evaluate(e => { e.focus({ focusVisible: true }) })
      assert.ok(await page.evaluate(w => document.activeElement.matches(w), where), `${where} takes the focus`)
      const ring = await seen() || await page.evaluate(() => { const s = getComputedStyle(document.activeElement.closest('.composer') ?? document.body); return s.outlineStyle !== 'none' })
      assert.ok(ring, where)
    }
    await scene(page, 'board')
    const board = page.locator('[data-canvas]')
    await board.evaluate(e => { e.focus({ focusVisible: true }) })
    if (await board.evaluate(e => e === document.activeElement)) assert.ok(await seen(), 'the board')
  })

  it('a long list says how many it has, and one without a known end says so', {}, async page => {
    await scene(page, 'talk')
    const places = await page.locator('article').evaluateAll(all => all.map(a => [+a.getAttribute('aria-posinset'), +a.getAttribute('aria-setsize')]))
    assert.ok(places.length > 3)
    places.forEach(([at, of], i) => { assert.equal(at, places[0][0] + i); assert.ok(of === -1 || of >= at) })
  })

  it('two things said in a row are both spoken', {}, async page => {
    await enter(page)
    await control(page, 'allgemein').focus()
    for (let i = 0; i < 2; i++) await page.keyboard.press('Control+Shift+ArrowDown')
    const said = page.locator('#say p')
    await said.nth(1).waitFor({ state: 'attached' })
    for (const line of await said.allTextContents()) assert.match(line, /allgemein/)
  })

  it('APP-123 in a list the arrows, Home and End move, right and left reach the buttons of an entry or fold it, and Shift+F10 opens its menu', {}, async page => {
    await scene(page, 'talk')
    await control(page, 'allgemein').focus()
    await page.keyboard.press('ArrowDown')
    assert.equal(await focused(page), 'pläne')
    await page.keyboard.press('ArrowUp')
    await page.keyboard.press('ArrowRight')
    assert.match(await focused(page), /Menü/)
    await page.keyboard.press('ArrowLeft')
    assert.equal(await focused(page), 'allgemein')
    await page.keyboard.press('Shift+F10')
    await page.getByRole('menu').waitFor()
    await page.keyboard.press('Escape')
    assert.equal(await focused(page), 'allgemein')
    await page.keyboard.press('End')
    const last = await focused(page)
    await page.keyboard.press('Home')
    assert.notEqual(await focused(page), last)
    await scene(page, 'rooms')
    const fold = control(page, 'Projekte')
    await fold.focus()
    for (const [key, open] of [['ArrowLeft', 'false'], ['ArrowRight', 'true']]) {
      await page.keyboard.press(key)
      assert.equal(await fold.getAttribute('aria-expanded'), open, key)
      assert.equal(await focused(page), 'Projekte')
    }
  })
})
