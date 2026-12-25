// Addresses, the browser's back button and Escape, with the real history of a real browser.
import assert from 'node:assert/strict'
import { control, everywhere, ORIGIN, serve } from './site.mjs'

const path = page => page.evaluate(() => location.pathname + location.search)
const button = (page, name) => page.getByRole('button', { name, exact: true })

async function enter(page, at = '/') {
  await serve(page)
  await page.goto(ORIGIN + at)
  await control(page, 'E-Mail-Adresse').fill('rafi@example.test')
  await control(page, 'Passwort').fill('correct horse')
  await page.keyboard.press('Enter')
  page.problems = []
}

everywhere(it => {
  it('back and forward walk through the channels, and an address opens the same page again', {}, async page => {
    await enter(page)
    await control(page, 'Nachricht an #allgemein').waitFor()
    const first = await path(page)
    assert.match(first, /^\/s\/\d+\/c\/\d+\?side=members$/)
    await button(page, 'pläne').click()
    await control(page, 'Nachricht an #pläne').waitFor()
    const second = await path(page)
    await page.goBack()
    await control(page, 'Nachricht an #allgemein').waitFor()
    assert.equal(await path(page), first)
    await page.goForward()
    await control(page, 'Nachricht an #pläne').waitFor()
    await page.reload()
    await control(page, 'Nachricht an #pläne').waitFor()
    assert.equal(await path(page), second)
  })

  it('the way out of the settings is a step back, also by Escape, and leaves nothing behind to come back to', {}, async page => {
    await enter(page)
    await button(page, 'pläne').click()
    await control(page, 'Nachricht an #pläne').waitFor()
    const before = await path(page), long = await page.evaluate(() => history.length)
    for (const leave of [() => button(page, 'Zurück').click(), () => page.keyboard.press('Escape'), () => page.goBack()]) {
      await button(page, 'Dein Konto').click()
      await page.getByRole('menuitem', { name: 'Einstellungen' }).click()
      await button(page, 'Sprache und Zeit').click()
      await page.waitForURL('**/settings/language')
      await leave()
      await control(page, 'Nachricht an #pläne').waitFor()
      assert.equal(await path(page), before)
    }
    assert.equal(await page.evaluate(() => history.length), long + 1)
  })

  it('back closes an open dialog and stays on the page', {}, async page => {
    await enter(page)
    await control(page, 'Nachricht an #allgemein').waitFor()
    await button(page, 'pläne').click()
    await control(page, 'Nachricht an #pläne').waitFor()
    const here = await path(page)
    await button(page, 'Server hinzufügen').click()
    await page.getByRole('dialog').waitFor()
    await page.goBack()
    await page.getByRole('dialog').waitFor({ state: 'hidden' })
    assert.equal(await path(page), here)
  })

  it('back closes a menu or a question without an address of its own, and only the next one leaves the page', {}, async page => {
    await enter(page)
    await control(page, 'Nachricht an #allgemein').waitFor()
    const first = await path(page)
    await button(page, 'pläne').click()
    await control(page, 'Nachricht an #pläne').waitFor()
    const here = await path(page)
    const over = page.locator('dialog')
    for (const go of ['goBack', 'goBack', 'goForward']) {
      if (go === 'goForward') { await page.goBack(); await control(page, 'Nachricht an #allgemein').waitFor() }
      const stay = await path(page)
      await button(page, 'Mehr zur Nachricht').click()
      await page.getByRole('menu').waitFor()
      await page[go]()
      await over.waitFor({ state: 'detached' })
      assert.equal(await path(page), stay, go)
    }
    assert.equal(await path(page), first)
    await page.goForward()
    await control(page, 'Nachricht an #pläne').waitFor()
    assert.equal(await path(page), here)
  })

  it('whoever opens a link signed out goes there after signing in', {}, async page => {
    await enter(page, '/settings/language')
    await page.getByRole('heading', { name: 'Sprache und Zeit' }).waitFor()
    assert.equal(await path(page), '/settings/language')
  })

  it('the edge of the channel list follows the mouse, folds it when pulled far, and opens again with Enter', {}, async page => {
    await enter(page)
    await control(page, 'Nachricht an #allgemein').waitFor()
    const edge = page.getByRole('separator', { name: 'Breite der Kanalliste' }), list = page.locator('.rooms-pane')
    const width = async () => Math.round((await list.boundingBox()).width)
    const pull = async by => {
      const b = await edge.boundingBox()
      await page.mouse.move(b.x + b.width / 2, 300)
      await page.mouse.down()
      await page.mouse.move(b.x + b.width / 2 + by, 300, { steps: 4 })
      await page.mouse.up()
    }
    assert.equal(await width(), 240)
    await pull(60)
    assert.equal(await width(), 300)
    await edge.dblclick()
    assert.equal(await width(), 240)
    await pull(-120)
    await list.waitFor({ state: 'detached' })
    assert.equal(Math.round((await page.locator('.rail').boundingBox()).width), 64)
    await edge.focus()
    await page.keyboard.press('Enter')
    assert.equal(await width(), 200)
  })

  it('the quick switcher works by keyboard alone, and no shortcut acts while a word is composed', {}, async page => {
    await enter(page)
    await control(page, 'Nachricht an #allgemein').waitFor()
    await page.evaluate(() => document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', [/Mac/.test(navigator.platform) ? 'metaKey' : 'ctrlKey']: true, bubbles: true, cancelable: true, isComposing: true })))
    assert.equal(await control(page, 'Wohin?').count(), 0)
    await page.keyboard.press(await page.evaluate(() => /Mac/.test(navigator.platform)) ? 'Meta+k' : 'Control+k')
    await control(page, 'Wohin?').waitFor()
    await page.keyboard.type('#')
    await page.keyboard.press('ArrowDown')
    await page.keyboard.press('Enter')
    await control(page, 'Nachricht an #pläne').waitFor()
    assert.equal(await control(page, 'Wohin?').count(), 0)
  })

  it('what is said for a moment stands above the field to write in, also during a call', {}, async page => {
    await enter(page)
    const field = control(page, 'Nachricht an #allgemein'), rooms = page.getByRole('navigation', { name: 'Kanäle' })
    const said = async () => {
      await rooms.getByRole('button', { name: 'allgemein', exact: true }).click({ button: 'right' })
      await page.getByRole('menuitem', { name: 'Link zum Kanal kopieren' }).click()
      // The same words said again take the place of the notice that is still there, so both are measured in one step.
      const [end, begin] = await (await page.waitForFunction(field => {
        const toast = [...document.querySelectorAll('[role=status]')].find(e => e.textContent.includes('Kopiert') && e.checkVisibility())
        return toast && [toast.getBoundingClientRect().bottom, field.getBoundingClientRect().top]
      }, await field.elementHandle())).jsonValue()
      assert.ok(end <= begin, `the notice ends at ${end}, the field begins at ${begin}`)
    }
    await said()
    await rooms.getByRole('button', { name: /^Wohnzimmer/ }).first().click()
    await button(page, 'Beitreten').click()
    await rooms.getByRole('button', { name: 'allgemein', exact: true }).click()
    await button(page, 'Verlassen').waitFor()
    await said()
    // Nobody answers here for the calls, and some browsers report that.
    page.problems = page.problems.filter(p => !p.includes('/media'))
  })
})
