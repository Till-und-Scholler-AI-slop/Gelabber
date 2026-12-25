// What a person does with mouse, keyboard and finger, in all three engines. `BROWSERS=webkit` picks one.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { control, everywhere, focused, ORIGIN, scene, serve } from './site.mjs'

/** What is written in the open channel: messages, or a forum's posts. The members beside it are a list as well. */
const list = page => page.locator('[role=feed]:is([aria-label=Nachrichten], [aria-label=Beiträge])')
const place = page => list(page).evaluate(f => ({ top: f.scrollTop, end: f.scrollHeight - f.scrollTop - f.clientHeight, rows: f.childElementCount }))
const other = (page, text) => page.evaluate(t => window.demo.write('app_other', t), text)

/** A finger rests on this until the menu is there, and is lifted over what stands there then. */
const hold = where => where.evaluate(async e => {
  const b = e.getBoundingClientRect(), at = { bubbles: true, cancelable: true, pointerType: 'touch', clientX: b.x + Math.min(100, b.width / 2), clientY: b.y + 10 }
  e.dispatchEvent(new PointerEvent('pointerdown', at))
  // As a person does: until the menu is there, however slow the computer is.
  for (let i = 0; i < 100 && !document.querySelector('[role=menu]'); i++) await new Promise(r => setTimeout(r, 50))
  e.dispatchEvent(new PointerEvent('pointerup', at))
  document.querySelector('[role=menu] button')?.dispatchEvent(new MouseEvent('click', at))
})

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

  it('whoever answered a message goes on writing without a click', {}, async page => {
    await scene(page, 'write')
    const box = control(page, 'Nachricht an #allgemein')
    await box.fill('')
    await page.locator('article').last().click({ button: 'right', position: { x: 200, y: 12 } })
    await page.getByRole('menuitem', { name: 'Antworten' }).click()
    await page.keyboard.type('Ich')
    await page.keyboard.press('Enter')
    await page.locator('article', { hasText: 'Ich' }).last().waitFor()
    assert.equal(await focused(page), 'Nachricht an #allgemein')
    await page.keyboard.type('auch')
    assert.equal(await box.inputValue(), 'auch')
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
    assert.equal(await focused(page), 'Reaktion: Daumen hoch')
    await page.keyboard.press('ArrowDown')
    assert.equal(await focused(page), 'Reaktion: rotes Herz')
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
    // A press on the very message that was asked for its menu is a press beside the menu, too.
    await page.mouse.click(box.x + 200, box.y + 20, { button: 'right' })
    await page.getByRole('menu').waitFor()
    await page.locator('article').last().getByRole('button', { name: 'Antworten' }).click()
    await page.getByRole('menu').waitFor({ state: 'detached' })
  })

  it('the right mouse button on a mention opens the menu of the message, and on a link that of the browser', {}, async page => {
    await scene(page, 'talk-more')
    const feed = page.getByRole('feed', { name: 'Nachrichten' })
    for (const kind of ['a[class^=mention]', 'a[href^=http]']) {
      await feed.locator(kind).first().click({ button: 'right' })
      if (kind.includes('mention')) await page.getByRole('menuitem', { name: 'Antworten', exact: true }).waitFor()
      else assert.equal(await page.getByRole('menu').count(), 0)
      await page.keyboard.press('Escape')
      await page.getByRole('menu').waitFor({ state: 'detached' })
    }
  })

  it('a screen reader hears which of all members a row is, headings not counted', {}, async page => {
    await scene(page, 'members')
    const rows = await page.locator('[role=article][aria-setsize]:has(> .members-one)').evaluateAll(all => all.map(r => [r.ariaPosInSet, r.ariaSetSize]))
    assert.ok(rows.length > 2)
    assert.deepEqual(rows, rows.map((_, i) => [String(i + 1), String(rows.length)]))
  })

  it('a menu that opens from a row of a menu stands where that row was', {}, async page => {
    await scene(page, 'rail')
    await page.getByRole('button', { name: /^Werkstatt/ }).first().click({ button: 'right' })
    const row = page.getByRole('menuitem', { name: 'Zu Ordner hinzufügen' })
    const was = await row.boundingBox()
    await row.click()
    await row.waitFor({ state: 'detached' })
    const now = await page.getByRole('menu').boundingBox()
    assert.ok(Math.abs(now.x - was.x) < 2 && now.y >= was.y, `the menu stands at ${now.x}, ${now.y}, the row was at ${was.x}, ${was.y}`)
  })

  it('APP-033 a dialog keeps the focus inside, starts on the harmless button and gives it back', {}, async page => {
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

  it('APP-315 a page that takes the place of another gets the focus itself, and the link past the lists stays away', {}, async page => {
    await scene(page, 'delete')
    await page.keyboard.press('Escape')
    await control(page, 'Servermenü').click()
    await page.getByRole('menuitem', { name: 'Servereinstellungen' }).click()
    await page.waitForFunction(() => location.pathname.includes('/settings'))
    assert.ok(await page.evaluate(() => document.querySelector('main').contains(document.activeElement)))
  })

  it('APP-093 Escape closes the quick switcher that a key opened, and gives the focus back', {}, async page => {
    await scene(page, 'empty-room')
    const box = control(page, 'Nachricht an #pläne')
    await box.click()
    for (const typed of ['', 'allg']) {
      await page.keyboard.press('Control+k')
      await page.locator('dialog').waitFor()
      if (typed) await page.keyboard.type(typed)
      assert.equal(await page.locator('dialog [role=radiogroup]').count(), 0)
      await page.keyboard.press('Escape')
      await page.locator('dialog').waitFor({ state: 'detached' })
      assert.equal(await focused(page), 'Nachricht an #pläne')
    }
  })

  it('APP-315 an arrow key walks along buttons that stand together and presses none of them', {}, async page => {
    await scene(page, 'empty-room')
    await page.keyboard.press('Control+k')
    await page.keyboard.type('a')
    const hits = page.locator('dialog [role=group] button')
    await hits.nth(1).waitFor()
    await hits.first().focus()
    await page.keyboard.press('ArrowDown')
    assert.ok(await hits.nth(1).evaluate(e => e === document.activeElement))
    assert.equal(await page.locator('dialog').count(), 1)
  })

  it('SRV-015 in a field for a longer text Enter begins a new line', {}, async page => {
    await scene(page, 'delete')
    await page.keyboard.press('Escape')
    await control(page, 'Servermenü').click()
    await page.getByRole('menuitem', { name: 'Servereinstellungen' }).click()
    const field = control(page, 'Willkommenstext')
    await field.fill('eins')
    await field.press('End')
    await page.keyboard.press('Enter')
    await page.keyboard.type('zwei')
    assert.equal(await field.inputValue(), 'eins\nzwei')
  })

  it('a dangerous dialog that needs the password has the cursor in its field, any other one on its way out', {}, async page => {
    await scene(page, 'security-delete')
    assert.equal(await focused(page), 'Aktuelles Passwort')
    await scene(page, 'delete')
    assert.equal(await focused(page), 'Abbrechen')
  })

  it('a menu that grows while it is open stays inside the window', {}, async page => {
    await scene(page, 'talk')
    await page.getByRole('button', { name: 'Dein Konto' }).click()
    const menu = page.getByRole('menu')
    await menu.waitFor()
    await menu.evaluate(m => { for (let i = 0; i < 3; i++) m.append(m.lastElementChild.cloneNode(true)) })
    await page.waitForFunction(() => document.querySelector('[role=menu]').getBoundingClientRect().bottom <= innerHeight - 8)
  })

  it('the editor of a theme begins at its top, and the button that saves stands under the page', {}, async page => {
    await scene(page, 'themes')
    await page.getByRole('button', { name: 'Neues Theme' }).click()
    const name = page.getByRole('textbox', { name: 'Name', exact: true })
    await name.waitFor()
    const field = await name.boundingBox(), save = await page.getByRole('button', { name: 'Speichern' }).boundingBox()
    assert.ok(field.y > 0 && field.y < 300, `the name stands at ${field.y}`)
    assert.ok(Math.abs(save.x + save.width - field.x - field.width) < 24, `${save.x + save.width} and ${field.x + field.width}`)
  })

  it('deleting a message leaves the focus near it', {}, async page => {
    await scene(page, 'delete')
    await control(page, 'Löschen').click()
    await page.locator('dialog').waitFor({ state: 'detached' })
    assert.equal(await page.locator('article').count(), 7)
    assert.notEqual(await focused(page), 'BODY')
  })

  it('a pane that its own button closes leaves the focus on the page', {}, async page => {
    await scene(page, 'talk')
    await control(page, 'Schließen').focus()
    await page.keyboard.press('Enter')
    await control(page, 'Schließen').waitFor({ state: 'hidden' })
    assert.notEqual(await focused(page), 'BODY')
  })

  it('a row that grows later, as with a picture or a font that comes late, keeps the reader at the end', {}, async page => {
    await scene(page, 'talk')
    assert.ok((await place(page)).end < 2)
    await list(page).evaluate(f => new Promise(done => {
      const row = f.querySelector('article p')
      new ResizeObserver((_, o) => { if (row.offsetHeight > 300) { o.disconnect(); requestAnimationFrame(() => requestAnimationFrame(done)) } }).observe(row)
      row.style.paddingBottom = '300px'
    }))
    assert.ok((await place(page)).end < 2)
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
    await page.getByText('Noch eine', { exact: true }).waitFor()
    assert.ok((await place(page)).end < 2)
  })

  it('whom deletions below bring to the end is at the end, and follows what is new', {}, async page => {
    await scene(page, 'talk')
    await list(page).evaluate(f => { f.scrollTop -= 45 })
    await page.locator('.to-newest-button').waitFor()
    await page.locator('article', { hasText: 'Passt mir auch' }).last().dispatchEvent('contextmenu', { clientX: 600, clientY: 400, bubbles: true })
    await control(page, 'Löschen').click()
    await control(page, 'Löschen').click()
    await page.locator('.to-newest-button').waitFor({ state: 'hidden' })
    await other(page, 'Neu am Ende')
    await page.getByText('Neu am Ende', { exact: true }).waitFor()
    assert.ok((await place(page)).end < 2)
  })

  it('a list of posts keeps its place when the guidelines open above it or a post moves up, and shows at its top what is new', { height: 420 }, async page => {
    await scene(page, 'forum')
    const post = page.getByRole('button', { name: /^Welcher Weg/ }), below = () => post.evaluate(e => e.getBoundingClientRect().top - e.closest('[role=feed]').getBoundingClientRect().top)
    await control(page, 'Richtlinien').click()
    assert.equal((await place(page)).top, 0)
    await control(page, 'Richtlinien').click()
    await list(page).evaluate(f => { f.scrollTop = 160 })
    const was = await below()
    await control(page, 'Richtlinien').click()
    assert.ok(Math.abs(await below() - was) < 2)
    await control(page, 'Richtlinien').click()
    await list(page).evaluate(f => { f.scrollTop = 0 })
    await other(page, 'Doch, seit gestern.')
    const first = page.getByRole('button', { name: /^Brauchen wir einen Parkschein/ })
    assert.equal((await place(page)).top, 0)
    assert.ok((await first.boundingBox()).y < (await post.boundingBox()).y)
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

  it('a new page takes over the reading at its title, when what had the focus went with the old one', {}, async page => {
    await scene(page, 'talk')
    await page.getByRole('navigation', { name: 'Kanäle' }).getByText('pläne', { exact: true }).click({ button: 'right' })
    await page.getByRole('menuitem', { name: 'Kanal bearbeiten' }).click()
    await page.waitForFunction(() => document.activeElement.matches('main h2'))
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

  it('suggestions stay at their field when they get fewer and when the keyboard of a phone takes half the window', { width: 390, touch: true }, async page => {
    await scene(page, 'offer', true)
    const gap = () => page.evaluate(() => document.querySelector('.composer').getBoundingClientRect().top - document.querySelector('.suggestions').getBoundingClientRect().bottom)
    const at = async (what, change) => {
      await change()
      await page.waitForFunction(() => { const by = document.querySelector('.composer')?.getBoundingClientRect().top - document.querySelector('.suggestions')?.getBoundingClientRect().bottom; return by >= 0 && by < 12 }, null, { timeout: 5000 }).catch(async () => assert.fail(`${what}: ${await gap()} between both`))
    }
    await at('open', async () => {})
    await at('fewer', () => page.keyboard.type('mi'))
    await at('more', async () => { await page.keyboard.press('Backspace'); await page.keyboard.press('Backspace') })
    await at('keyboard', () => page.setViewportSize({ width: 390, height: 450 }))
  })

  it('a long name gives way to the time of the message, which stays on one line', { width: 390, touch: true }, async page => {
    await scene(page, 'direct-call', true)
    const [name, time] = await page.locator('.message-head').first().evaluate(e => [...e.children].map(x => { const r = x.getBoundingClientRect(); return { left: r.left, right: r.right, height: r.height } }))
    assert.ok(time.height < 30 && name.height < 30, `${name.height} and ${time.height} high`)
    assert.ok(time.left >= name.right && time.right <= 390 - 16, `the time ends at ${time.right}`)
  })

  it('a list that opens over its field leaves the label in sight', { height: 460 }, async page => {
    await scene(page, 'mod-safety')
    const open = page.getByRole('button', { name: /^Konto muss älter sein als: / })
    await open.click()
    const menu = await page.getByRole('menu').boundingBox(), field = await page.locator('.field', { has: open }).boundingBox()
    assert.ok(menu.y + menu.height <= field.y, `the list ends at ${menu.y + menu.height}, the field begins at ${field.y}`)
  })

  it('MSG-023 formatted text can be read while its message is edited', {}, async page => {
    await scene(page, 'talk')
    await page.getByRole('textbox', { name: 'Nachricht an #allgemein' }).press('ArrowUp')
    const box = page.getByRole('textbox', { name: 'Nachricht bearbeiten' })
    await box.fill('**sehr gut**')
    await page.locator('.inks').waitFor()
    const shown = await box.screenshot()
    await page.locator('.inks').evaluate(e => e.replaceChildren())
    assert.notDeepEqual(shown, await box.screenshot())
    // For its pictures Playwright adds a style to the page, which WebKit refuses.
    page.problems = page.problems.filter(p => !p.startsWith('Refused to apply a stylesheet'))
  })

  it('a right click on a word opens the menu of its message, and on marked text that of the browser', {}, async page => {
    await scene(page, 'talk')
    const words = page.locator('article', { hasText: 'Passt mir auch' }).last().locator('p').last()
    const { x, y } = await words.boundingBox()
    await page.mouse.click(x + 12, y + 10, { button: 'right' })
    await page.getByRole('menu').waitFor()
    await page.keyboard.press('Escape')
    await page.getByRole('menu').waitFor({ state: 'detached' })
    await page.evaluate(() => addEventListener('contextmenu', e => setTimeout(() => { window.ours = e.defaultPrevented; e.preventDefault() })))
    await words.selectText()
    await page.mouse.click(x + 12, y + 10, { button: 'right' })
    await page.waitForFunction(() => window.ours !== undefined)
    assert.equal(await page.evaluate(() => window.ours), false)
  })

  it('in the chat beside a call everything for a message stands in one row', {}, async page => {
    await scene(page, 'call-chat')
    const chat = page.getByRole('form', { name: /^Nachricht an/ })
    const rows = () => chat.locator('.composer-row').evaluate(el => new Set([...el.children].map(x => Math.round(x.getBoundingClientRect().bottom))).size)
    assert.equal(await rows(), 1)
    await chat.getByRole('textbox').fill('Bis gleich')
    await chat.getByRole('button', { name: 'Senden' }).waitFor()
    assert.equal(await rows(), 1)
    await chat.getByRole('button', { name: 'Mehr zur Nachricht' }).click()
    await page.getByRole('menu').getByText('Formatierung').waitFor()
  })

  it('a link that leaves the app asks first', {}, async page => {
    await scene(page, 'talk')
    await page.locator('article a[href^="https://bahn.example"]').click()
    await page.getByRole('dialog').getByText('Gelabber verlassen?').waitFor()
    assert.equal(page.context().pages().length, 1)
  })

  it('SRV-200 the faces of those who go to an event stand without the bullets of a list', {}, async page => {
    await scene(page, 'plans')
    const faces = page.locator('article li')
    await faces.first().waitFor()
    assert.deepEqual([...new Set(await faces.evaluateAll(all => all.map(e => getComputedStyle(e).display)))], ['flex'])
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

  it('on a phone a row follows a finger to the left and answers when it is let go far enough', { width: 390, touch: true }, async page => {
    await scene(page, 'talk', true)
    const row = page.locator('article', { hasText: 'Passt mir auch' }).last()
    const drag = (way, down = 0) => row.evaluate(async (e, [way, down]) => {
      const b = e.getBoundingClientRect(), from = way < 0 ? b.right - 60 : b.x + 60
      const at = (x, y) => ({ bubbles: true, cancelable: true, pointerType: 'touch', isPrimary: true, clientX: from + x, clientY: b.y + 10 + y })
      e.dispatchEvent(new PointerEvent('pointerdown', at(0, 0)))
      for (let i = 1; i <= 5; i++) e.dispatchEvent(new PointerEvent('pointermove', at(way * i / 5, down * i / 5)))
      const moved = e.style.translate
      e.dispatchEvent(new PointerEvent('pointerup', at(way, down)))
      return moved
    }, [way, down])
    const answers = page.getByRole('button', { name: 'Nicht antworten' })
    assert.equal(await row.evaluate(e => getComputedStyle(e).touchAction), 'pan-y pinch-zoom')
    assert.equal(await drag(-40), '-40px')
    assert.equal(await drag(-20, 80), '')
    assert.equal(await drag(80), '')
    assert.equal(await answers.count(), 0)
    assert.equal(await drag(-140), '-96px')
    await answers.waitFor()
    assert.equal(await row.evaluate(e => e.style.translate), '')
  })

  it('the list of emoji works with the arrow keys and stays open with Shift', {}, async page => {
    await scene(page, 'talk')
    const box = control(page, 'Nachricht an #allgemein')
    await box.click()
    await page.keyboard.press('Control+Alt+KeyO')
    await page.locator('.emoji-list button').first().waitFor()
    await page.waitForFunction(() => document.activeElement.tagName === 'INPUT')
    const on = () => page.evaluate(() => document.activeElement.textContent)
    await page.keyboard.press('ArrowDown')
    const first = await on()
    await page.keyboard.press('ArrowRight')
    const second = await on()
    await page.keyboard.press('ArrowDown')
    const under = await on()
    assert.equal(new Set([first, second, under]).size, 3)
    await page.keyboard.press('ArrowUp')
    assert.equal(await on(), second)
    await page.keyboard.press('Shift+Enter')
    assert.equal(await on(), second)
    assert.equal(await box.inputValue(), second)
    await page.keyboard.press('Enter')
    await page.locator('.emoji-list').waitFor({ state: 'detached' })
    assert.equal(await box.inputValue(), second + second)
    // Enter in the search takes the first one it found.
    await page.keyboard.press('Control+Alt+KeyO')
    await page.waitForFunction(() => document.activeElement.tagName === 'INPUT')
    await page.keyboard.type('pizza')
    await page.waitForFunction(() => document.querySelector('.emoji-list button')?.textContent === '🍕')
    await page.keyboard.press('Enter')
    await page.locator('.emoji-list').waitFor({ state: 'detached' })
    assert.equal(await box.inputValue(), second + second + '🍕')
  })

  it('the message that somebody jumps to is marked and stays where it is', {}, async page => {
    await scene(page, 'pins')
    const left = () => list(page).evaluate(f => [...new Set([...f.querySelectorAll('article')].map(e => e.getBoundingClientRect().left))])
    const before = await left()
    await page.locator('aside [role=listitem] button, aside li button').first().click()
    await page.locator('[data-seen]').waitFor()
    assert.deepEqual(await left(), before)
  })

  it('MSG-102 the number of reactions stands beside its emoji, not below it', {}, async page => {
    await scene(page, 'reactors')
    const [emoji, count] = await page.locator('dialog [role=tab]').first().evaluate(e => [...e.children].map(x => x.getBoundingClientRect().toJSON()))
    assert.ok(count.left >= emoji.right && count.bottom <= emoji.bottom + 4, JSON.stringify([emoji, count]))
  })

  it('every emoji in the list is inside of its popover', {}, async page => {
    await scene(page, 'talk')
    await control(page, 'Nachricht an #allgemein').click()
    await page.keyboard.press('Control+Alt+KeyO')
    await page.locator('.emoji-list button').first().waitFor()
    const [inside, outside] = await page.locator('.emoji-list').evaluate(e => [[...e.querySelectorAll('button')].map(b => b.getBoundingClientRect().right), e.closest('dialog').getBoundingClientRect().right])
    assert.ok(inside.every(x => x <= outside), `${Math.max(...inside)} is beyond ${outside}`)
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

  it('one window tells a notice, none while a window is in front, and a press on it leads into the client', {}, async page => {
    // The browser's service worker is not part of this test, so what it is asked to show is only written down.
    const pretend = () => {
      window.shown = []
      const worker = {
        showNotification: async (title, o) => { shown = shown.filter(n => n.tag !== o.tag); shown.push({ title, ...o, close() { shown = shown.filter(n => n !== this) } }) },
        getNotifications: async ({ tag } = {}) => shown.filter(n => !tag || n.tag === tag),
        pushManager: {
          getSubscription: async () => window.signed ?? null,
          subscribe: async ({ applicationServerKey: key }) => {
            if (window.refuses) throw new Error('no')
            const bytes = Uint8Array.from(atob(key.replaceAll('-', '+').replaceAll('_', '/')), c => c.charCodeAt(0))
            return window.signed = { options: { applicationServerKey: bytes.buffer }, endpoint: `https://push.example.org/${key}`, toJSON() { return { endpoint: this.endpoint, keys: { p256dh: 'p', auth: 'a' } } }, unsubscribe: async () => { window.signed = null } }
          },
        },
      }
      const heard = new EventTarget()
      Object.defineProperty(navigator, 'serviceWorker', { value: Object.assign(heard, { register: async () => worker, ready: Promise.resolve(worker) }) })
      window.Notification = class { static permission = 'default'; static async requestPermission() { this.permission = 'granted' } }
    }
    await page.addInitScript(pretend)
    const other = await page.context().newPage()
    await other.addInitScript(pretend)
    await other.route('**/*', route => route.request().url().endsWith('.js') ? route.fulfill({ contentType: 'text/javascript', body: readFileSync(new URL('../site/notices.js', import.meta.url)) }) : route.fulfill({ contentType: 'text/html', body: '' }))
    await other.goto(ORIGIN)
    await scene(page, 'talk')
    const begin = p => p.evaluate(async () => {
      const { notices } = await import('/notices.js')
      window.told = []
      window.mine = notices(x => told.push(x), percent => told.push({ percent }))
      await mine.orders.AskNotices()
    })
    await begin(page)
    await begin(other)
    assert.deepEqual(await page.evaluate(() => told), [{ Notices: { may: 'Yes' } }])
    const show = (p, text, tag = 'room.4') => p.evaluate(([text, tag]) => mine.orders.Show([{ tag, title: 'Mira', text, path: '/d/4?m=7', picture: '', percent: 40, quiet: true }]), [text, tag])
    const texts = p => p.evaluate(() => shown.map(n => n.body))
    // `waitForFunction` takes the promise of an async function for a yes, so this asks itself.
    const front = (p, is) => p.evaluate(async is => { while ((await navigator.locks.query()).held.some(l => l.name === 'gelabber-front') !== is) await new Promise(r => setTimeout(r, 5)) }, is)
    // The page itself is a window in front until now.
    await page.evaluate(() => { document.hasFocus = () => false; dispatchEvent(new Event('blur')) })
    await front(page, false)
    const both = [show(page, 'Hallo'), show(other, 'Hallo')]
    await Promise.all(both)
    assert.equal((await texts(page)).length + (await texts(other)).length, 1)
    const teller = (await texts(page)).length ? page : other
    assert.deepEqual(await teller.evaluate(() => [told.at(-1), shown[0].silent, shown[0].data.path]), [{ percent: 40 }, true, '/d/4?m=7'])
    await teller.evaluate(() => mine.orders.Hide({ tag: 'room.5' }))
    assert.equal((await texts(teller)).length, 1)
    await teller.evaluate(() => mine.orders.Hide({ tag: '' }))
    assert.equal((await texts(teller)).length, 0)
    await other.evaluate(() => mine.front(true))
    await front(other, true)
    await show(page, 'Noch da?', 'room.6')
    assert.deepEqual(await texts(page), [])
    // What a push showed already is not shown again.
    await other.evaluate(() => { shown = [{ tag: 'room.7', body: 'schon da', data: { message: 7 } }]; mine.front(false) })
    await front(other, false)
    await show(other, 'Hallo', 'room.7')
    assert.deepEqual(await texts(other), ['schon da'])
    // A browser may never say that a notice stands. The next message of the conversation still finds a window that tells it.
    await page.evaluate(() => { navigator.serviceWorker.ready.then(w => { w.showNotification = () => { window.stuck = true; return new Promise(() => {}) } }) })
    void show(page, 'Hallo', 'room.8').catch(() => {})
    await page.waitForFunction(() => window.stuck)
    await other.evaluate(() => navigator.locks.request('gelabber-notice room.8', { signal: AbortSignal.timeout(15_000) }, () => {}))
    await show(other, 'Bist du da?', 'room.8')
    assert.ok((await texts(other)).includes('Bist du da?'))
    const follow = key => other.evaluate(async key => { await mine.orders.Follow({ key }); return told.at(-1) }, key)
    // Another key of the server needs another subscription.
    for (const key of ['AQ-_', 'AQ-_', 'BQ-_']) assert.deepEqual(await follow(key), { Following: { endpoint: `https://push.example.org/${key}`, p256dh: 'p', auth: 'a' } })
    assert.deepEqual(await other.evaluate(async () => { await mine.orders.Unfollow(); return [told.at(-1), signed] }), [{ Unfollowed: { endpoint: 'https://push.example.org/BQ-_' } }, null])
    await other.evaluate(() => { window.refuses = true })
    assert.deepEqual(await follow('AQ-_'), { Following: { endpoint: '', p256dh: '', auth: '' } })
    await page.evaluate(() => navigator.serviceWorker.dispatchEvent(new MessageEvent('message', { data: { visit: '/quatsch' } })))
    await page.getByText('gibt es nicht').first().waitFor()
  })

  it('ACC-169 input counts in every page of the app, and in other programs once the browser may tell', {}, async page => {
    const file = readFileSync(new URL('../site/touch.js', import.meta.url))
    const pretend = () => {
      window.told = []
      window.leave = 'none'
      window.IdleDetector = class extends EventTarget {
        static async requestPermission() { window.asked = true; if (leave === 'asks') window.leave = 'given'; return leave }
        async start({ signal }) { if (leave !== 'given') throw new Error('no leave'); window.eye = this; this.userState = 'idle'; this.signal = signal }
        says(state) { this.userState = state; this.dispatchEvent(new Event('change')) }
      }
    }
    const other = await page.context().newPage()
    for (const p of [page, other]) {
      await p.addInitScript(pretend)
      await p.clock.install()
      await p.route('**/*', route => route.request().url().endsWith('.js') ? route.fulfill({ contentType: 'text/javascript', body: file }) : route.fulfill({ contentType: 'text/html', body: '<button>x</button>' }))
      await p.goto(ORIGIN)
      await p.evaluate(async () => { const { touches } = await import('/touch.js'); window.mine = touches(x => told.push(x)) })
    }
    const told = p => p.evaluate(() => told)
    await page.keyboard.press('a')
    await page.keyboard.press('b')
    assert.deepEqual(await told(page), ['Used'])
    // The other page heard of it.
    await other.waitForFunction(() => told.length === 1)
    await page.clock.runFor(31_000)
    await page.mouse.move(5, 5)
    assert.deepEqual(await told(page), ['Used', 'Used'])
    const watch = on => page.evaluate(async on => { told.length = 0; await mine.Sense({ on }); return told }, on)
    await page.clock.runFor(31_000)
    assert.deepEqual(await watch(true), [{ Watching: { on: false } }])
    await page.evaluate(() => { window.leave = 'asks' })
    assert.deepEqual(await watch(true), [{ Watching: { on: true } }])
    await page.evaluate(() => eye.says('active'))
    assert.deepEqual((await told(page)).slice(1), ['Used'])
    await page.clock.runFor(61_000)
    const worked = (await told(page)).length
    assert.ok(worked > 2)
    await page.evaluate(() => eye.says('idle'))
    await page.clock.runFor(120_000)
    assert.equal((await told(page)).length, worked)
    // Whoever turns it off is watched no longer.
    assert.deepEqual(await watch(false), [])
    assert.equal(await page.evaluate(() => eye.signal.aborted), true)
    await page.evaluate(() => { eye.says('active') })
    await page.clock.runFor(61_000)
    assert.deepEqual(await told(page), [])
    // A page that has the leave starts without a question.
    await page.evaluate(() => { window.asked = false })
    assert.deepEqual(await watch(true), [{ Watching: { on: true } }])
    assert.equal(await page.evaluate(() => asked), false)
  })

  it('APP-252 APP-268 the icon of the tab gets a red dot, and the installed app a number', {}, async page => {
    await page.addInitScript(() => {
      window.badges = []
      navigator.setAppBadge = async n => { badges.push(n) }
      navigator.clearAppBadge = async () => { badges.push(0) }
    })
    await scene(page, 'talk')
    await page.evaluate(async () => {
      const link = document.querySelector('link[rel="icon"]') ?? document.head.appendChild(Object.assign(document.createElement('link'), { rel: 'icon' }))
      link.href = '/api/files/1'
      window.icon = () => link.href
      const { notices } = await import('/notices.js')
      window.mine = notices(() => {}, () => {})
    })
    const mark = m => page.evaluate(m => mine.orders.Mark({ 0: m }), m)
    // The corner where the dot stands.
    const corner = () => page.evaluate(async () => {
      const picture = new Image(), pen = document.createElement('canvas').getContext('2d')
      picture.src = icon()
      await picture.decode()
      pen.drawImage(picture, 0, 0, 64, 64)
      return [...pen.getImageData(46, 46, 1, 1).data]
    })
    const dotted = page.waitForFunction.bind(page, () => icon().startsWith('data:'))
    await mark('Some')
    await dotted()
    assert.deepEqual(await corner(), [0xe5, 0x48, 0x4d, 255])
    // Another icon that the person chooses gets the dot too.
    await page.evaluate(() => { document.querySelector('link[rel="icon"]').href = '/api/files/2' })
    await dotted()
    await mark({ Count: { n: 3 } })
    await mark('None')
    await page.waitForFunction(() => icon().endsWith('/api/files/2'))
    // Read again before the picture was drawn: no dot may stay.
    await page.evaluate(() => { mine.orders.Mark({ 0: 'Some' }); mine.orders.Mark({ 0: 'None' }) })
    await page.waitForTimeout(200)
    assert.match(await page.evaluate(() => icon()), /files\/2$/)
    assert.deepEqual(await page.evaluate(() => badges), [0, 3, 0, 0, 0])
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

  it('APP-315 F6 leads out of the message to the next area and Shift+F6 back, and Tab out of the search', {}, async page => {
    await scene(page, 'talk')
    const area = () => page.evaluate(() => { const e = document.activeElement.closest('nav,main,aside,[role=region]'); return e && `${e.tagName} ${e.ariaLabel ?? ''}` })
    await page.locator('textarea').first().focus()
    const first = await area(), seen = new Set([first])
    for (let i = 0; i < 8; i++) { await page.keyboard.press('F6'); seen.add(await area()) }
    for (const name of ['NAV Server', 'NAV Kanäle', 'ASIDE Mitglieder']) assert.ok(seen.has(name), `${name} in ${[...seen]}`)
    const here = await area()
    await page.keyboard.press('F6')
    await page.keyboard.press('Shift+F6')
    assert.equal(await area(), here)
    await scene(page, 'search')
    const box = control(page, 'Nachrichten suchen')
    await box.focus()
    await page.keyboard.press('Tab')
    assert.ok(!await box.evaluate(el => el === document.activeElement))
  })

  it('after sending, the cursor stands in the first field that is wrong', {}, async page => {
    const here = () => page.evaluate(() => document.activeElement.getAttribute('aria-label'))
    await scene(page, 'sign-in-wrong')
    assert.equal(await here(), 'Passwort')
    await scene(page, 'register')
    await page.getByRole('textbox', { name: 'Anzeigename' }).fill('Ada')
    await page.getByRole('button', { name: 'Konto erstellen' }).click()
    await page.locator('[aria-invalid=true]').first().waitFor()
    assert.equal(await here(), 'Benutzername')
    await page.getByRole('textbox', { name: 'Benutzername' }).fill('ada')
    await page.getByRole('textbox', { name: 'E-Mail-Adresse' }).fill('')
    await page.getByRole('button', { name: 'Konto erstellen' }).click()
    await page.locator('[aria-invalid=true]').first().waitFor()
    assert.equal(await here(), 'E-Mail-Adresse')
  })

  it('on a phone each way to go on with a refused message can be reached', { width: 360, touch: true }, async page => {
    await scene(page, 'sending')
    for (const name of ['Erneut senden', 'Bearbeiten', 'Verwerfen']) {
      const b = await page.getByRole('button', { name, exact: true }).first().boundingBox()
      assert.ok(b.x >= 0 && b.x + b.width <= 360, `${name} from ${b.x} to ${b.x + b.width}`)
    }
  })

  it('nothing sticks out of the window at any width, also with text twice as large', {}, async page => {
    for (const [width, zoom] of [[1280, 1], [900, 1], [720, 1], [390, 1], [320, 1], [390, 2]]) {
      await page.setViewportSize({ width, height: 700 })
      await scene(page, 'talk')
      // Whoever reads further up also has the button to the newest messages.
      await page.evaluate(z => { document.documentElement.style.fontSize = `${16 * z}px`; document.querySelector('.to-newest').parentElement.setAttribute('data-away', '') }, zoom)
      const out = await page.evaluate(() => [...document.querySelectorAll('#app *:not(svg *)')].filter(e => e.checkVisibility() && e.getBoundingClientRect().right > innerWidth + 1).map(e => `${e.tagName}.${e.getAttribute('class')}`))
      assert.deepEqual(out, [], `at ${width} times ${zoom}`)
      const words = await page.locator('.composer-text').evaluate(el => el.clientWidth / parseFloat(getComputedStyle(el).fontSize))
      assert.ok(words > 4.5, `room for only ${words} em of text at ${width} times ${zoom}`)
    }
  })

  it('what a button opens scrolls beside it, where the window is too low for all of it', {}, async page => {
    await page.setViewportSize({ width: 1280, height: 480 })
    await scene(page, 'call')
    await control(page, 'Mikrofon einstellen').click()
    const at = await page.evaluate(() => {
      const el = document.querySelector('dialog:popover-open'), box = el.getBoundingClientRect(), by = document.querySelector('[aria-label="Mikrofon einstellen"]').getBoundingClientRect()
      return { top: box.top, free: by.top - box.bottom, scrolls: el.scrollHeight > el.clientHeight }
    })
    assert.ok(at.top >= 8 && at.free >= 0 && at.scrolls, JSON.stringify(at))
  })

  it('every switch and choice says whether it is on, also one that nobody touched', {}, async page => {
    await scene(page, 'call')
    await control(page, 'Mikrofon einstellen').click()
    await control(page, 'Alle Audioeinstellungen').click()
    await page.getByRole('switch', { name: 'Räumlicher Klang' }).waitFor()
    const said = await page.evaluate(() => [...document.querySelectorAll('main [role=switch], main [role=radio], main [role=checkbox]')].map(el => el.getAttribute('aria-checked')))
    assert.ok(said.length > 10 && said.includes('true') && said.every(s => s === 'true' || s === 'false'), said.join())
  })

  it('in a call the header keeps the name and all its tools in the window, also beside a Live elsewhere', {}, async page => {
    for (const name of ['call', 'call-elsewhere', 'call-watch']) {
      await scene(page, name)
      for (const width of [1440, 1280, 1120, 900, 800, 720]) {
        await page.setViewportSize({ width, height: 700 })
        // The client draws the header again after the window told it the new width.
        await page.waitForFunction(width => document.querySelector('main')?.getBoundingClientRect().right <= width + 1 && document.querySelector('main .bar .bar-name').getBoundingClientRect().width > 56, width, { timeout: 5_000 }).catch(() => {})
        const [out, room] = await page.locator('main .bar').first().evaluate(head => {
          const right = head.getBoundingClientRect().right, title = head.querySelector('.bar-name')
          return [[...head.querySelectorAll('button')].filter(b => b.checkVisibility() && b.getBoundingClientRect().right > right + 1).map(b => b.ariaLabel ?? b.textContent), title.getBoundingClientRect().width]
        })
        assert.deepEqual(out, [], `${name} at ${width}`)
        assert.ok(room > 56, `${name} at ${width}: only ${room} points for the name`)
      }
    }
  })

  it('APP-048 on glass every button and row is at least 44 pixels high', { width: 390, touch: true }, async page => {
    for (const name of ['talk', 'settings-list', 'settings', 'finder', 'account', 'sign-in', 'inbox', 'about', 'call']) {
      await scene(page, name, true)
      await page.evaluate(() => document.fonts.ready.then(() => {}))
      // A link inside a text is as high as its line. What is smaller to the eye may take fingers around it.
      const low = await page.evaluate(() => [...document.querySelectorAll('button, [role=button], [role=menuitem], [role=radio], [role=switch], [role=tab], input, textarea')].filter(e => e.checkVisibility() && !e.closest('article') && !['file', 'hidden'].includes(e.type)).filter(e => {
        const after = getComputedStyle(e, '::after'), own = e.getBoundingClientRect().height
        return Math.max(own, after.content !== 'none' && after.position === 'absolute' ? parseFloat(after.height) || 0 : 0) < 43.5
      }).map(e => `${e.className} ${e.ariaLabel ?? e.textContent} ${e.getBoundingClientRect().height}`))
      assert.deepEqual(low, [], name)
    }
  })

  it('SRV-104 on glass a role that is mentioned stands in the line like a person does', { width: 390, touch: true }, async page => {
    await scene(page, 'talk', true)
    // The class has the colour of the role in it.
    const high = await page.evaluate(() => [1, 12].map(n => {
      const el = document.createElement('button')
      el.className = `mention-${n}`
      el.textContent = '@Koch'
      document.querySelector('[role=feed] article p').append(el)
      return el.getBoundingClientRect().height
    }))
    for (const h of high) assert.ok(h > 10 && h < 26, String(h))
  })

  it('MSG-160 the message that a hit leads to stands in line with the others, and a long filter stays inside of the pane', {}, async page => {
    await scene(page, 'search')
    const pane = page.locator('aside')
    await pane.locator('button').filter({ hasText: /see/i }).last().click()
    const lit = page.locator('[data-seen] article')
    await lit.waitFor()
    const left = await page.locator('[role=feed] article').evaluateAll(all => [...new Set(all.map(a => a.getBoundingClientRect().x))])
    assert.equal(left.length, 1)
    const box = control(page, 'Nachrichten suchen')
    await box.fill('after:2026-01-01 before:2026-12-24')
    await page.keyboard.press('Enter')
    const off = pane.getByRole('button', { name: / entfernen$/ })
    await off.waitFor()
    assert.ok(await off.evaluate(b => b.getBoundingClientRect().right <= document.querySelector('aside').getBoundingClientRect().right))
  })

  it('MSG-054 a right click on the name or the picture of an author opens the menu of the person, and Tab passes the picture', {}, async page => {
    await scene(page, 'talk')
    const row = page.locator('article', { hasText: 'Wer kommt am Samstag' })
    const name = row.getByRole('link', { name: 'Mira Lang', exact: true })
    for (const place of [name, row.locator('.message-face')]) {
      await place.click({ button: 'right' })
      await page.getByRole('menuitem', { name: 'Profil', exact: true }).waitFor()
      await page.keyboard.press('Escape')
      await page.getByRole('menu').waitFor({ state: 'detached' })
    }
    // A screen reader hears the author once.
    assert.equal(await name.count(), 1)
    assert.equal(await row.locator('.message-face').evaluate(el => el.tabIndex), -1)
    await row.locator('.message-face').click()
    await page.getByRole('complementary', { name: 'Profil' }).getByRole('heading', { name: 'Mira Lang' }).waitFor()
  })

  it('a notice is as wide as its words, and the composer below it can be pressed', {}, async page => {
    await scene(page, 'talk')
    await page.locator('article').last().click({ button: 'right' })
    await page.getByRole('menuitem', { name: 'Text kopieren', exact: true }).click()
    const notice = page.locator('.toast')
    await notice.waitFor()
    assert.ok(await notice.evaluate(n => n.scrollWidth <= n.clientWidth))
    await page.locator('main textarea').last().click({ timeout: 2000 })
  })

  it('MSG-140 on a phone a long press on a link brings its own sheet, and opening it from there asks first', { width: 390, touch: true }, async page => {
    await scene(page, 'talk', true)
    await hold(page.getByRole('link', { name: 'https://bahn.example/see' }))
    await page.getByRole('menuitem', { name: 'Adresse kopieren' }).waitFor()
    for (const row of await page.getByRole('menuitem').all()) assert.ok(Math.round((await row.boundingBox()).height) >= 44, await row.innerText())
    // A finger does not get there before the page listens to it again.
    await page.waitForFunction(at => Date.now() > at, Date.now() + 450)
    await page.getByRole('menuitem', { name: 'Link öffnen' }).click()
    await page.getByRole('button', { name: 'Seite öffnen' }).waitFor()
    assert.equal(await page.getByRole('menuitem', { name: 'Adresse kopieren' }).count(), 0)
  })

  it('on a phone a long press opens the menu as a sheet and presses nothing in it', { width: 390, touch: true }, async page => {
    await scene(page, 'talk', true)
    await hold(page.locator('article').last())
    const menu = await page.getByRole('menu').boundingBox()
    assert.equal(menu.width, 390)
    assert.ok(Math.abs(menu.y + menu.height - 800) < 5)
    for (const b of await page.getByRole('menuitem').all()) assert.ok(Math.round((await b.boundingBox()).height) >= 44, await b.innerText())
  })

  it('MSG-092 the last emoji of the list is reached by scrolling, and never more than 240 rows are there at once', {}, async page => {
    await scene(page, 'talk')
    await page.getByRole('button', { name: /^Emoji/ }).last().click()
    const list = page.locator('.emoji-list').last()
    await list.getByRole('button').first().waitFor()
    const first = await list.getByRole('button').first().getAttribute('aria-label')
    const names = async end => {
      await list.evaluate((l, end) => { l.scrollTop = end ? l.scrollHeight : 0 }, end)
      assert.ok(await list.evaluate(l => l.childElementCount) <= 240)
      return list.getByRole('button')[end ? 'last' : 'first']().getAttribute('aria-label')
    }
    const until = async (end, name) => { for (let i = 0; i < 50; i++) if (await names(end) === name) return true; return false }
    assert.ok(await until(true, 'Flagge: Wales'), await names(true))
    assert.ok(await until(false, first), await names(false))
  })

  it('SRV-074 a role with a long name leaves the menu of the member inside the row', {}, async page => {
    await scene(page, 'mod-members')
    const role = page.locator('.mod-role-name').first()
    await role.waitFor()
    const [row, role_right, menu] = await role.evaluate(el => {
      el.textContent = 'Eine Rolle mit einem wirklich sehr langen Namen '.repeat(3)
      const row = el.closest('.mod-row'), right = x => x.getBoundingClientRect().right
      return [right(row), right(el.parentElement), right([...row.querySelectorAll('button')].at(-1))]
    })
    assert.ok(menu <= row + 0.5, `${menu} > ${row}`)
    assert.ok(role_right < menu - 20, `${role_right} covers ${menu}`)
  })
})
