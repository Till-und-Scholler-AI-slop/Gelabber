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

  it('whoever opens a link signed out goes there after signing in', {}, async page => {
    await enter(page, '/settings/language')
    await page.getByRole('heading', { name: 'Sprache und Zeit' }).waitFor()
    assert.equal(await path(page), '/settings/language')
  })
})
