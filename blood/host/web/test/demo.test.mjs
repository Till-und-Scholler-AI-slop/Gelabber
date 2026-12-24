// The page that visitors try before they have an account: `host/web/demo`, built with `tools/web.sh demo`.
import assert from 'node:assert/strict'
import { control, everywhere, ORIGIN } from './site.mjs'

everywhere(it => {
  it('OPS-179 a visitor writes, joins a call and changes sound, picture and colours without an account, and nothing of it stays', {}, async page => {
    await page.goto(`${ORIGIN}/demo/index.html?language=de`)
    const press = name => control(page, name).click(), chosen = name => page.getByRole('radio', { name, exact: true }).and(page.locator('[aria-checked=true]')).waitFor()
    await page.getByRole('feed', { name: 'Nachrichten' }).getByRole('button', { name: 'Bild see.png' }).locator('img').first().evaluate(i => i.decode())
    await page.locator('main textarea').last().fill('Hallo von hier')
    await page.keyboard.press('Enter')
    await page.getByRole('feed', { name: 'Nachrichten' }).getByText('Hallo von hier', { exact: true }).waitFor()

    await page.getByRole('button', { name: /^Wohnzimmer/ }).first().click()
    await press('Beitreten')
    await press('Mikrofon einstellen')
    await page.getByRole('radio', { name: 'Push-to-Talk', exact: true }).click()
    await page.getByRole('radio', { name: 'Stark', exact: true }).click()
    await chosen('Push-to-Talk')
    await chosen('Stark')
    await page.keyboard.press('Escape')
    await press('Ton einstellen')
    const volume = page.getByRole('slider', { name: 'Lautstärke der Stimmen' }), before = await volume.inputValue()
    await volume.press('ArrowLeft')
    assert.ok(Number(await volume.inputValue()) < Number(before))
    await page.keyboard.press('Escape')
    await press('Live gehen')
    await control(page, 'Live beenden').waitFor()

    await press('Dein Konto')
    await press('Einstellungen')
    await press('Themes')
    const colour = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor), dark = await colour()
    await press('Gelabber Hell')
    await page.waitForFunction(old => getComputedStyle(document.body).backgroundColor !== old, dark)
    assert.deepEqual(await page.evaluate(() => [localStorage.length, sessionStorage.length, document.cookie]), [0, 0, ''])
  })
})
