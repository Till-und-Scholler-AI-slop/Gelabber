// What a person sees when the app cannot start or stops. It runs before everything else, so that it is
// there even when nothing else of the app is.
{
  const words = {
    de: { never: 'Gelabber konnte nicht geladen werden.', check: 'Prüfe deine Verbindung und lade die Seite neu.', stopped: 'Gelabber ist auf einen Fehler gestoßen.', gone: 'Lade die Seite neu, dann geht es dort weiter, wo du warst.', call: 'Dein Anruf läuft noch. Neu laden beendet ihn.', again: 'Neu laden' },
    en: { never: 'Gelabber could not be loaded.', check: 'Check your connection and reload the page.', stopped: 'Gelabber ran into an error.', gone: 'Reload the page to go on where you were.', call: 'Your call is still running. Reloading ends it.', again: 'Reload' },
  }
  /** `ran` says that the app was running before, `calls` that a call still is. */
  globalThis.broken = (ran = false, calls = false) => {
    if (document.getElementById('broken')) return
    const say = words[document.documentElement.lang === 'de' ? 'de' : 'en']
    const make = (tag, look, text) => Object.assign(document.createElement(tag), { className: look, textContent: text })
    const card = Object.assign(make('div', 'state', ''), { id: 'broken', role: 'alertdialog', ariaModal: 'true', ariaLabel: ran ? say.stopped : say.never })
    const again = make('button', 'main', say.again)
    again.onclick = () => location.reload()
    card.append(make('h2', 'state-title', ran ? say.stopped : say.never), make('p', 'state-text', ran ? calls ? say.call : say.gone : say.check), again)
    document.getElementById('splash')?.remove()
    // Over everything, also over an open dialog.
    card.popover = 'manual'
    document.body.append(card)
    card.showPopover?.()
    again.focus()
  }
  // The error of a script that did not load does not rise, but it can be caught on its way down.
  addEventListener('error', e => { if (e.target instanceof HTMLScriptElement) broken() }, true)
}
