// The keys of a call: what a browser really says about keys that are pressed and held.
import assert from 'node:assert/strict'
import { control, everywhere, scene } from './site.mjs'

everywhere(it => {
  it('a button takes the next key as its own: a combination, a lone key on its way up, a mouse button, and Escape changes nothing', {}, async page => {
    await scene(page, 'keys')
    const row = name => control(page, `Belegen: ${name}`)
    const taken = async (name, says, press) => {
      await row(name).click()
      await page.waitForFunction(() => document.activeElement.textContent.startsWith('Drücke die Tasten'))
      await press()
      await page.getByText(says, { exact: true }).first().waitFor()
      await row(name).waitFor()
    }
    await taken('Kamera', 'Strg+Alt+Umschalt+Y', () => page.keyboard.press('Control+Alt+Shift+KeyY'))
    await taken('Push-to-Talk', 'Umschalt rechts', () => page.keyboard.press('ShiftRight'))
    await taken('Anruf verlassen', 'Maustaste 4', () => page.evaluate(() => {
      for (const type of ['mousedown', 'mouseup']) document.activeElement.dispatchEvent(new MouseEvent(type, { button: 3, bubbles: true, cancelable: true }))
    }))
    await row('Kamera').click()
    await page.keyboard.press('Escape')
    await row('Kamera').waitFor()
    assert.equal(await page.getByText('Strg+Alt+Umschalt+Y', { exact: true }).count(), 1)
  })

  it('the letter of push-to-talk writes nothing while a call runs, except in a field, and is a letter again after it', {}, async page => {
    await scene(page, 'keys')
    for (const [name, key] of [['Push-to-Talk', 'v'], ['Sprachübertragung wechseln', 'F9']]) {
      await control(page, `Belegen: ${name}`).click()
      await page.waitForFunction(() => document.activeElement.textContent.startsWith('Drücke die Tasten'))
      await page.keyboard.press(key)
      await control(page, `Belegen: ${name}`).waitFor()
    }
    await control(page, 'Sofa').click()
    await control(page, 'Wohnzimmer').click()
    await control(page, 'Beitreten').click()
    await control(page, 'Verlassen').waitFor()
    await page.keyboard.press('F9')
    await control(page, 'pläne').click()
    const box = control(page, 'Nachricht an #pläne'), written = async () => { await page.evaluate(() => document.activeElement.blur()); await page.keyboard.press('v'); return box.inputValue() }
    assert.equal(await written(), '')
    // The notice of the key before stands above the field, also with the bar of the call under it.
    const [notice, field] = [await page.locator('.toast').first().boundingBox(), await page.locator('.composer').boundingBox()]
    assert.ok(notice.y + notice.height <= field.y, `${notice.y + notice.height} over ${field.y}`)
    await box.click()
    await page.keyboard.press('v')
    assert.equal(await box.inputValue(), 'v')
    await box.fill('')
    await control(page, 'Verlassen').click()
    await control(page, 'Verlassen').waitFor({ state: 'hidden' })
    assert.equal(await written(), 'v')
  })
})
