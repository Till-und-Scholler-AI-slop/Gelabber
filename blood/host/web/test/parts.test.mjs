// The parts of `kit` with mouse, keyboard and finger, on the page that shows them all.
import assert from 'node:assert/strict'
import { control, everywhere, focused, scene } from './site.mjs'

const order = page => page.locator('#app button', { hasText: /^Bausteine \d$/ }).allInnerTexts().then(all => all.map(s => s.at(-1)).join(''))
const middle = async at => { const b = await at.boundingBox(); return [b.x + b.width / 2, b.y + b.height / 2] }
const on = locator => locator.getAttribute('aria-checked')

everywhere(it => {
  it('a control tells its name and its shortcut after the pointer rested on it, and why it is off', {}, async page => {
    await scene(page, 'parts')
    const tip = page.locator('#tip')
    await page.locator('button[aria-label=Suchen]').hover()
    await tip.waitFor()
    assert.equal(await tip.locator('p').first().evaluate(p => p.firstChild.data), 'Suchen')
    assert.equal(await tip.locator('kbd').innerText(), 'Strg+K')
    await page.mouse.move(5, 5)
    await tip.waitFor({ state: 'hidden' })
    const off = page.locator('button', { hasText: 'Alle benachrichtigen' }).first()
    await page.mouse.move(...await middle(off))
    await tip.waitFor()
    assert.equal(await tip.innerText(), 'Du brauchst das Recht dazu.')
  })

  it('focus that the page moves shows the name of a control after a key, and not after a tap or a click', {}, async page => {
    await scene(page, 'parts')
    const tip = page.locator('#tip'), move = () => page.locator('button[aria-label=Suchen]').evaluate(el => { document.activeElement.blur(); el.focus({ focusVisible: true }) })
    await page.mouse.click(5, 5)
    await move()
    assert.equal(await tip.isVisible(), false)
    await page.keyboard.press('Shift')
    await move()
    assert.match(await tip.innerText(), /^Suchen/)
  })

  it('a sign beside a name says what it stands for, though it is no control', {}, async page => {
    await scene(page, 'members')
    const tip = page.locator('#tip')
    await page.mouse.move(...await middle(page.locator('.members-mark[aria-description=Inhaber]')))
    await tip.waitFor()
    assert.equal(await tip.innerText(), 'Inhaber')
  })

  it('in a narrow window the members lie at the right edge, from top to bottom', { width: 1000 }, async page => {
    await scene(page, 'members')
    const list = page.getByRole('dialog', { name: 'Mitglieder' })
    await list.evaluate(el => Promise.all(el.getAnimations().map(a => a.finished)))
    const { x, y, width, height } = await list.boundingBox()
    const { width: w, height: h } = page.viewportSize()
    assert.deepEqual([x + width, y, height].map(Math.round), [w, 0, h])
  })

  it('a row is dragged to another place, put back by Escape, and moved with the keyboard', {}, async page => {
    await scene(page, 'parts')
    const row = n => page.locator('button', { hasText: `Bausteine ${n}` })
    await row(4).scrollIntoViewIfNeeded()
    const [x, y] = await middle(row(1)), [, low] = await middle(row(3))
    await page.mouse.move(x, y)
    await page.mouse.down()
    await page.mouse.move(x, y + 20)
    await page.mouse.move(x, low + 10)
    await page.locator('#drop').waitFor()
    assert.equal(await order(page), '1234')
    await page.mouse.up()
    assert.equal(await order(page), '2314')
    await page.mouse.move(x, y)
    await page.mouse.down()
    await page.mouse.move(x, low + 10)
    await page.keyboard.press('Escape')
    await page.mouse.up()
    assert.equal(await order(page), '2314')
    await row(2).focus()
    await page.keyboard.press('Control+Shift+ArrowDown')
    assert.equal(await order(page), '3214')
  })

  it('an edge is pulled with the mouse and moved with the arrow keys', {}, async page => {
    await scene(page, 'parts')
    const grip = page.getByRole('separator', { name: 'Mehr' })
    await grip.scrollIntoViewIfNeeded()
    const [x, y] = await middle(grip)
    await page.mouse.move(x, y)
    await page.mouse.down()
    await page.mouse.move(x + 60, y, { steps: 3 })
    await page.mouse.up()
    assert.equal(await grip.getAttribute('aria-valuenow'), '260')
    await grip.focus()
    await page.keyboard.press('ArrowLeft')
    assert.equal(await grip.getAttribute('aria-valuenow'), '244')
  })

  it('a slider is set with the keyboard and says its value in words', {}, async page => {
    await scene(page, 'parts')
    const slider = page.getByRole('slider', { name: 'Lautstärke' })
    await slider.focus()
    await page.keyboard.press('ArrowRight')
    assert.equal(await slider.getAttribute('aria-valuetext'), '85 %')
    assert.equal(await page.getByRole('progressbar').getAttribute('aria-valuenow'), '42')
  })

  it('arrow keys go through tabs and choices, and Tab stops once in each', {}, async page => {
    await scene(page, 'parts')
    await page.getByRole('tab', { name: 'Knöpfe, 4' }).focus()
    await page.keyboard.press('ArrowRight')
    assert.equal(await page.getByRole('tab', { name: 'Felder' }).getAttribute('aria-selected'), 'true')
    assert.equal(await focused(page), 'Felder')
    await page.getByRole('radio', { name: 'Bernstein' }).focus()
    await page.keyboard.press('ArrowUp')
    assert.equal(await on(page.getByRole('radio', { name: 'Schiefer' })), 'true')
    // Safari's Tab key skips all buttons unless the person wants it otherwise, so the order itself is looked at.
    assert.deepEqual(await page.locator('[role=radio]').evaluateAll(all => all.map(e => e.tabIndex)), [-1, -1, 0])
  })

  it('a long select is searched, Enter takes the first hit, and the focus comes back', {}, async page => {
    await scene(page, 'parts')
    await control(page, 'Land: Auswählen').click()
    assert.equal(await focused(page), 'Suchen')
    await page.keyboard.type('schw')
    assert.equal(await page.getByRole('menu').locator('button').count(), 2)
    await page.keyboard.press('Enter')
    assert.equal(await focused(page), 'Land: Schweden')
  })

  it('a shortcut works everywhere but under a dialog', {}, async page => {
    await scene(page, 'parts')
    const sound = page.getByRole('switch', { name: 'Ton bei Nachrichten' }).first()
    assert.equal(await on(sound), 'true')
    await page.keyboard.press('Control+Shift+M')
    assert.equal(await on(sound), 'false')
    await page.locator('button', { hasText: 'Löschen' }).first().click()
    await page.getByRole('dialog').waitFor()
    await page.keyboard.press('Control+Shift+M')
    assert.equal(await on(page.locator('[role=switch]').first()), 'false')
  })

  it('a finger moves a row aside, and only far enough counts', { width: 390, touch: true }, async page => {
    await scene(page, 'parts', true)
    const swipe = by => page.locator('button', { hasText: 'Bausteine 2' }).evaluate((e, by) => {
      const b = e.getBoundingClientRect()
      const at = x => ({ bubbles: true, cancelable: true, pointerType: 'touch', isPrimary: true, clientX: b.x + 150 + x, clientY: b.y + 10 })
      e.dispatchEvent(new PointerEvent('pointerdown', at(0)))
      for (let i = 1; i <= 5; i++) e.dispatchEvent(new PointerEvent('pointermove', at(by * i / 5)))
      e.dispatchEvent(new PointerEvent('pointerup', at(by)))
    }, by)
    const count = () => page.locator('p', { hasText: /^\d+ gewischt$/ }).innerText()
    await swipe(-40)
    assert.equal(await count(), '0 gewischt')
    await swipe(-140)
    assert.equal(await count(), '1 gewischt')
  })

  it('a field for several lines carries its own frame while somebody writes, only the composer lights up as a whole', {}, async page => {
    const frame = at => at.evaluate(el => getComputedStyle(el).outlineStyle)
    await scene(page, 'feedback')
    const field = page.locator('form textarea').first()
    await field.focus()
    assert.deepEqual([await frame(field), await frame(page.locator('form.contact-form'))], ['solid', 'none'])
    await scene(page, 'talk')
    const text = page.locator('form.composer textarea')
    await text.focus()
    assert.deepEqual([await frame(text), await frame(page.locator('form.composer'))], ['none', 'solid'])
  })
})
