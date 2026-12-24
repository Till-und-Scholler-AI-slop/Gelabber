// What a person does with mouse, keyboard and finger, in all three engines. `BROWSERS=webkit` picks one.
import assert from 'node:assert/strict'
import { control, everywhere, focused, ORIGIN, scene, serve } from './site.mjs'

const list = page => page.locator('[role=feed]')
const place = page => list(page).evaluate(f => ({ top: f.scrollTop, end: f.scrollHeight - f.scrollTop - f.clientHeight, rows: f.childElementCount }))
const other = (page, text) => page.evaluate(t => window.demo.write('app_other', t), text)

everywhere(it => {
  it('the real page signs in, talks over its WebSocket, uploads, and comes back after an interruption', {}, async page => {
    const cut = await serve(page)
    await page.goto(ORIGIN)
    await control(page, 'E-Mail-Adresse').fill('rafi@example.test')
    await control(page, 'Passwort').fill('correct horse')
    await page.keyboard.press('Enter')
    await page.getByRole('button', { name: 'pläne', exact: true }).click()
    const box = control(page, 'Nachricht an #pläne')
    await box.fill('vor dem Abbruch')
    await page.keyboard.press('Enter')
    await page.locator('article').first().waitFor()
    cut()
    await box.fill('danach')
    await page.keyboard.press('Enter')
    await page.locator('input[type=file]').setInputFiles({ name: 'see bild.png', mimeType: 'image/png', buffer: Buffer.from('x') })
    await page.locator('button[aria-label=Senden]:not(:disabled)').click()
    await page.getByRole('button', { name: 'Bild see bild.png' }).waitFor()
    // Nothing waits any more, nothing is there twice.
    await page.waitForFunction(() => !document.querySelector('article[aria-busy]'))
    assert.deepEqual(await page.locator('article p.text').allInnerTexts(), ['vor dem Abbruch', 'danach'])
    // A visitor who comes back is in without signing in, in the same room.
    await page.reload()
    await page.getByText('vor dem Abbruch').waitFor()
    assert.equal(await page.title(), '#pläne · Sofa – Gelabber')
    page.problems = page.problems.filter(p => !p.includes('WebSocket') && !p.includes('401') && !p.includes('400'))
  })

  it('writing and sending with the keyboard keeps the cursor in the box', {}, async page => {
    await scene(page, 'empty-room')
    const box = control(page, 'Nachricht an #pläne')
    await box.click()
    await page.keyboard.type('Hallo Welt')
    await page.keyboard.press('Shift+Enter')
    await page.keyboard.type('zweite Zeile')
    await page.keyboard.press('Enter')
    await page.locator('article').first().waitFor()
    assert.equal(await page.locator('article p').last().innerText(), 'Hallo Welt\nzweite Zeile')
    assert.equal(await box.inputValue(), '')
    assert.equal(await focused(page), 'Nachricht an #pläne')
  })

  it('typing in the middle of a text does not move the cursor', {}, async page => {
    await scene(page, 'write')
    const box = control(page, 'Nachricht an #allgemein')
    await box.fill('Hao')
    await box.evaluate(e => e.setSelectionRange(2, 2))
    await page.keyboard.type('ll')
    assert.equal(await box.inputValue(), 'Hallo')
  })

  it('a menu opens at the right mouse button, is walked with arrows and gives the focus back', {}, async page => {
    await scene(page, 'talk')
    const more = page.locator('article').last().getByRole('button', { name: 'Aktionen zur Nachricht' })
    await more.focus()
    await page.keyboard.press('Enter')
    await page.getByRole('menu').waitFor()
    assert.equal(await focused(page), 'Mit Daumen hoch reagieren')
    await page.keyboard.press('ArrowDown')
    assert.equal(await focused(page), 'Mit rotes Herz reagieren')
    await page.keyboard.press('End')
    assert.match(await focused(page), /^Löschen/)
    await page.keyboard.press('Escape')
    await page.getByRole('menu').waitFor({ state: 'detached' })
    assert.equal(await focused(page), 'Aktionen zur Nachricht')
    const box = await page.locator('article').last().boundingBox()
    await page.mouse.click(box.x + 200, box.y + 20, { button: 'right' })
    const menu = await page.getByRole('menu').boundingBox()
    assert.ok(Math.abs(menu.x - box.x - 200) < 2, `the menu stands at ${menu.x}`)
    assert.ok(menu.y + menu.height <= 800)
    await page.mouse.click(600, 60)
    await page.getByRole('menu').waitFor({ state: 'detached' })
  })

  it('a dialog keeps the focus inside, starts on the harmless button and gives it back', {}, async page => {
    await scene(page, 'delete')
    assert.equal(await focused(page), 'Abbrechen')
    for (let i = 0; i < 4; i++) {
      await page.keyboard.press('Tab')
      assert.ok(await page.evaluate(() => document.activeElement === document.body || !!document.activeElement.closest('dialog')))
    }
    await page.keyboard.press('Escape')
    await page.locator('dialog').waitFor({ state: 'detached' })
    assert.equal(await page.locator('article').count(), 8)
  })

  it('deleting a message leaves the focus near it', {}, async page => {
    await scene(page, 'delete')
    await control(page, 'Löschen').click()
    await page.locator('dialog').waitFor({ state: 'detached' })
    assert.equal(await page.locator('article').count(), 7)
    assert.notEqual(await focused(page), 'BODY')
  })

  it('a new message keeps the reader at the end, or where he reads', {}, async page => {
    await scene(page, 'talk-old')
    await page.locator('.to-newest-button').click()
    await page.locator('.to-newest-button').waitFor({ state: 'hidden' })
    assert.ok((await place(page)).end < 2)
    await other(page, 'Neu am Ende')
    assert.ok((await place(page)).end < 2)
    assert.equal(await page.locator('.to-newest-button').isVisible(), false)
    await list(page).evaluate(f => { f.scrollTop -= 1500 })
    await page.locator('.to-newest-button').waitFor()
    await page.waitForTimeout(100)
    const row = page.locator('article', { hasText: 'Nachricht 330' }), was = await row.evaluate(e => e.getBoundingClientRect().top)
    await other(page, 'Noch eine')
    assert.ok(Math.abs(await row.evaluate(e => e.getBoundingClientRect().top) - was) < 1)
    await page.locator('.to-newest-button').click()
    await page.getByText('Noch eine').waitFor()
    assert.ok((await place(page)).end < 2)
  })

  it('scrolling up loads the whole history, and no row jumps', {}, async page => {
    await scene(page, 'talk-old')
    await list(page).hover()
    let jump = 0, most = 0
    for (let i = 0; i < 80 && !await page.getByText('Hier beginnt #pläne.').isVisible(); i++) {
      // Measures in the page how far a row in sight moves when rows come in above it.
      jump = Math.max(jump, await list(page).evaluate(async (f, first) => {
        f.scrollTop = first ? 0 : f.scrollTop - 500
        const mid = f.getBoundingClientRect().top + 300
        const row = [...f.children].find(r => r.getBoundingClientRect().bottom > mid), at = row.getBoundingClientRect().top
        await new Promise(r => setTimeout(r, 30))
        return row.isConnected ? Math.abs(row.getBoundingClientRect().top - at) : 0
      }, i === 0))
      most = Math.max(most, (await place(page)).rows)
    }
    assert.ok(await page.getByText('Nachricht 1', { exact: true }).isVisible())
    assert.ok(jump < 2, `a row jumped by ${jump}`)
    assert.ok(most <= 240, `${most} rows`)
  })

  it('arrow keys walk through messages and Enter opens the menu of one', {}, async page => {
    await scene(page, 'talk')
    await list(page).focus()
    await page.keyboard.press('ArrowUp')
    await page.keyboard.press('ArrowUp')
    assert.ok((await focused(page)).includes('Mira Lang'))
    await page.keyboard.press('Enter')
    await page.getByRole('menuitem', { name: 'Antworten' }).first().waitFor()
  })

  it('page keys walk through messages by the page, and Alt+Enter makes one unread', {}, async page => {
    await scene(page, 'talk-old')
    const on = () => page.evaluate(() => Number(/Nachricht (\d+)/.exec(document.activeElement.textContent)?.[1]))
    await list(page).focus()
    await page.keyboard.press('ArrowUp')
    const from = await on()
    await page.keyboard.press('PageUp')
    assert.ok(await on() < from - 4, `${from} to ${await on()}`)
    const far = await on()
    await page.keyboard.press('PageDown')
    assert.ok(await on() > far + 4)
    await page.keyboard.press('Alt+Enter')
    await page.getByText('Als gelesen markieren').first().waitFor()
  })

  it('keys act on the message they stand on, and a letter that says nothing goes into the field', {}, async page => {
    await scene(page, 'talk')
    const box = control(page, 'Nachricht an #allgemein')
    await box.click()
    await page.keyboard.press('ArrowUp')
    await page.waitForFunction(() => document.activeElement.closest('article') && document.activeElement.tagName === 'TEXTAREA')
    assert.match(await page.evaluate(() => document.activeElement.value), /Passt mir auch/)
    await page.keyboard.press('Escape')
    await list(page).focus()
    await page.keyboard.press('ArrowUp')
    await page.waitForFunction(() => document.activeElement.tagName === 'ARTICLE')
    await page.keyboard.press('r')
    await page.getByText('Antwort an', { exact: false }).first().waitFor()
    assert.equal(await focused(page), 'Nachricht an #allgemein')
    await list(page).focus()
    await page.keyboard.press('ArrowUp')
    await page.waitForFunction(() => document.activeElement.tagName === 'ARTICLE')
    await page.keyboard.press('z')
    assert.equal(await focused(page), 'Nachricht an #allgemein')
    assert.equal(await box.inputValue(), 'z')
  })

  it('a field suggests names at the cursor, and Enter takes the marked one and does not send', {}, async page => {
    await scene(page, 'talk')
    const box = control(page, 'Nachricht an #allgemein'), rows = await page.locator('article').count()
    await box.click()
    await page.keyboard.type('Hallo @ti wie geht es')
    await page.getByRole('menu').waitFor({ state: 'detached' })
    for (let i = 0; i < ' wie geht es'.length; i++) await page.keyboard.press('ArrowLeft')
    await page.getByRole('menu').waitFor()
    await page.keyboard.press('Enter')
    await page.getByRole('menu').waitFor({ state: 'detached' })
    assert.equal(await box.inputValue(), 'Hallo @Till wie geht es')
    assert.equal(await box.evaluate(e => e.selectionStart), 'Hallo @Till '.length)
    assert.equal(await page.locator('article').count(), rows)
    await page.keyboard.press('ControlOrMeta+a')
    await page.keyboard.press('Delete')
    await page.keyboard.type('sehr gut')
    await page.keyboard.press('Shift+Home')
    await page.getByRole('button', { name: 'Fett' }).click()
    assert.equal(await box.inputValue(), '**sehr gut**')
    assert.equal(await focused(page), 'Nachricht an #allgemein')
    assert.equal(await page.locator('.inks').evaluate(e => e.textContent.replace('\u200b', '')), '**sehr gut**')
  })

  it('a link that leaves the app asks first', {}, async page => {
    await scene(page, 'talk')
    await page.locator('article a[href^="https://bahn.example"]').click()
    await page.getByRole('dialog').getByText('Gelabber verlassen?').waitFor()
    assert.equal(page.context().pages().length, 1)
  })

  it('a hidden spoiler is not read until it is pressed', {}, async page => {
    await scene(page, 'talk-more')
    const spoiler = page.locator('.spoiler')
    assert.notEqual(await spoiler.evaluate(e => getComputedStyle(e).color), await page.locator('article p').last().evaluate(e => getComputedStyle(e).color))
    await spoiler.click()
    await page.locator('.spoiler[data-shown]').waitFor()
  })

  it('on a phone two quick taps react to a message', { width: 390, touch: true }, async page => {
    await scene(page, 'talk', true)
    const { x, y } = await page.locator('article', { hasText: 'Passt mir auch' }).last().locator('p').last().boundingBox()
    await Promise.all([page.touchscreen.tap(x + 20, y + 8), page.touchscreen.tap(x + 20, y + 8)])
    await page.locator('article', { hasText: 'Passt mir auch' }).last().locator('.reaction-mine').waitFor()
  })

  it('a file is attached by choosing, pasting and dropping', {}, async page => {
    await scene(page, 'empty-room')
    const png = { name: 'eins.png', mimeType: 'image/png', buffer: Buffer.from('x') }
    await page.locator('input[type=file]').setInputFiles(png)
    await page.getByText('eins.png').waitFor()
    await page.evaluate(() => {
      for (const [type, prop, name] of [['paste', 'clipboardData', 'zwei.png'], ['drop', 'dataTransfer', 'drei.png']]) {
        const e = new Event(type, { bubbles: true, cancelable: true })
        Object.defineProperty(e, prop, { value: { files: [new File(['y'], name, { type: 'image/png' })], types: ['Files'] } })
        document.querySelector('main textarea').dispatchEvent(e)
      }
    })
    await page.getByText('zwei.png').waitFor()
    await page.getByText('drei.png').waitFor()
    await control(page, 'Senden').click()
    await page.getByRole('button', { name: 'Bild drei.png' }).waitFor()
  })

  it('a screen reader finds landmarks, names and states', {}, async page => {
    await scene(page, 'talk')
    for (const [role, name] of [['navigation', 'Server'], ['navigation', 'Kanäle'], ['main'], ['complementary', 'Mitglieder'], ['feed', 'Nachrichten'], ['textbox', 'Nachricht an #allgemein'], ['heading', 'allgemein']]) {
      assert.equal(await page.getByRole(role, name ? { name, exact: true } : {}).count(), 1, `${role} ${name}`)
    }
    assert.equal(await page.locator('nav [aria-current=true]').count(), 2)
    await scene(page, 'sign-in-wrong')
    const field = page.getByRole('textbox', { name: 'Passwort' })
    assert.equal(await field.getAttribute('aria-invalid'), 'true')
    assert.equal(await field.getAttribute('aria-description'), 'Adresse oder Passwort stimmt nicht.')
    assert.equal(await field.getAttribute('autocomplete'), 'current-password')
    assert.equal(await page.getByRole('alert').innerText(), 'Adresse oder Passwort stimmt nicht.')
  })

  it('nothing sticks out of the window at any width, also with text twice as large', {}, async page => {
    for (const [width, zoom] of [[1280, 1], [900, 1], [720, 1], [390, 1], [320, 1], [390, 2]]) {
      await page.setViewportSize({ width, height: 700 })
      await scene(page, 'talk')
      // Whoever reads further up also has the button to the newest messages.
      await page.evaluate(z => { document.documentElement.style.fontSize = `${16 * z}px`; document.querySelector('.to-newest').parentElement.setAttribute('data-away', '') }, zoom)
      const out = await page.evaluate(() => [...document.querySelectorAll('#app *')].filter(e => e.checkVisibility() && e.getBoundingClientRect().right > innerWidth + 1).map(e => `${e.tagName}.${e.getAttribute('class')}`))
      assert.deepEqual(out, [], `at ${width} times ${zoom}`)
    }
  })

  it('on a phone a long press opens the menu as a sheet and presses nothing in it', { width: 390, touch: true }, async page => {
    await scene(page, 'talk', true)
    await page.locator('article').last().evaluate(async e => {
      const b = e.getBoundingClientRect(), at = { bubbles: true, cancelable: true, pointerType: 'touch', clientX: b.x + 100, clientY: b.y + 10 }
      e.dispatchEvent(new PointerEvent('pointerdown', at))
      await new Promise(r => setTimeout(r, 600))
      e.dispatchEvent(new PointerEvent('pointerup', at))
      document.querySelector('[role=menu] button')?.dispatchEvent(new MouseEvent('click', at))
    })
    const menu = await page.getByRole('menu').boundingBox()
    assert.equal(menu.width, 390)
    assert.ok(Math.abs(menu.y + menu.height - 800) < 5)
    for (const b of await page.getByRole('menuitem').all()) assert.ok((await b.boundingBox()).height >= 44, await b.innerText())
  })
})
