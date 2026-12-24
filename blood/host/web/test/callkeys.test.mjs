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
})
