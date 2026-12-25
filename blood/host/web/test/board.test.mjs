// The whiteboard under a real pointer.
import assert from 'node:assert/strict'
import { everywhere, scene } from './site.mjs'

const canvas = page => page.locator('[data-canvas]')
/** Where the view stands and how large it is drawn, as the browser has it. */
const lens = page => canvas(page).evaluate(el => {
  const { a, e, f } = new DOMMatrix([...el.querySelectorAll('*')].find(x => x.style?.transform.includes('scale')).style.transform)
  return { size: a, x: e, y: f }
})
const lines = page => page.locator('[data-ink] polyline').evaluateAll(all => all.map(p => p.getAttribute('points')))

async function board(page, coarse) {
  await scene(page, 'board', coarse)
  await canvas(page).waitFor()
  await page.waitForFunction(() => document.querySelectorAll('[data-ink] polyline').length > 3)
  const b = await canvas(page).boundingBox()
  return { x: b.x + b.width / 2, y: b.y + b.height / 2 }
}

everywhere(it => {
  it('a pressed pointer draws a line where it goes', {}, async page => {
    const { x, y } = await board(page)
    await page.getByRole('radio', { name: 'Stift' }).or(page.getByRole('button', { name: 'Stift', exact: true })).first().click()
    const had = await lines(page)
    await page.mouse.move(x - 60, y + 100)
    await page.mouse.down()
    await page.mouse.move(x + 60, y + 140, { steps: 8 })
    await page.mouse.up()
    await page.waitForFunction(n => document.querySelectorAll('[data-ink] polyline').length === n, had.length + 1)
    const fresh = (await lines(page)).filter(p => !had.includes(p))
    assert.equal(fresh.length, 1)
    const at = fresh[0].trim().split(/[ ,]+/).map(Number), { size } = await lens(page)
    assert.ok(Math.abs((at.at(-2) - at[0]) * size - 120) <= 3 && Math.abs((at.at(-1) - at[1]) * size - 40) <= 3, fresh[0])
  })

  it('a press with the note tool opens a note that takes what is typed at once', {}, async page => {
    const { x, y } = await board(page)
    await page.getByRole('button', { name: 'Notiz', exact: true }).click()
    await page.mouse.click(x + 200, y - 200)
    // Each of these letters chooses a tool when no note is open.
    await page.keyboard.type('Rasen vor neun')
    assert.equal(await page.getByRole('textbox', { name: 'Notiz schreiben' }).inputValue(), 'Rasen vor neun')
    await page.mouse.click(x - 200, y - 200)
    await page.getByRole('button', { name: /^Notiz von .*: Rasen vor neun$/ }).waitFor()
  })

  it('an own note is moved, opened and removed with the keyboard, and the letters still choose a tool', {}, async page => {
    const { x, y } = await board(page)
    await page.getByRole('button', { name: 'Notiz', exact: true }).click()
    await page.mouse.click(x + 200, y - 200)
    await page.keyboard.type('Rasen vor neun')
    await page.mouse.click(x - 200, y - 200)
    const note = page.getByRole('button', { name: /^Notiz von .*: Rasen vor neun$/ }), at = () => note.evaluate(e => e.style.translate.split(' ').map(parseFloat))
    await note.focus()
    const [left, top] = await at()
    await page.keyboard.press('ArrowRight')
    await page.keyboard.press('Shift+ArrowDown')
    assert.deepEqual(await at(), [left + 10, top + 50])
    await page.keyboard.press('Enter')
    await page.keyboard.type('!')
    assert.equal(await page.getByRole('textbox', { name: 'Notiz schreiben' }).inputValue(), 'Rasen vor neun!')
    await page.keyboard.press('Escape')
    await note.focus()
    await page.keyboard.press('v')
    await page.locator('[data-canvas].board').waitFor()
    await note.focus()
    await page.keyboard.press('Delete')
    await note.waitFor({ state: 'detached' })
  })

  it('the wheel moves the view, and with Ctrl it enlarges what lies under the pointer', {}, async page => {
    const { x, y } = await board(page), was = await lens(page)
    await page.mouse.move(x, y)
    await page.mouse.wheel(0, 40)
    const down = await lens(page)
    assert.deepEqual(down, { ...was, y: was.y - 40 })
    await page.keyboard.down('Control')
    await page.mouse.wheel(0, -40)
    await page.keyboard.up('Control')
    const large = await lens(page)
    assert.ok(large.size > down.size)
    // The page itself stays as large as it was.
    assert.equal(await page.evaluate(() => visualViewport.scale), 1)
  })

  it('two fingers move and enlarge the view and leave no line behind', { width: 390, touch: true }, async page => {
    const { x, y } = await board(page, true), had = (await lines(page)).length, was = await lens(page)
    await canvas(page).evaluate((el, { x, y }) => {
      // No finger of a test can be captured.
      el.setPointerCapture = () => {}
      const finger = (type, id, dx) => el.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, pointerType: 'touch', pointerId: id, clientX: x + dx, clientY: y }))
      finger('pointerdown', 11, -40); finger('pointerdown', 12, 40)
      finger('pointermove', 11, -80); finger('pointermove', 12, 80)
      finger('pointerup', 11, -80); finger('pointerup', 12, 80)
    }, { x, y })
    const now = await lens(page)
    assert.ok(Math.abs(now.size / was.size - 2) < .02, `${was.size} to ${now.size}`)
    assert.equal((await lines(page)).length, had)
  })
})
