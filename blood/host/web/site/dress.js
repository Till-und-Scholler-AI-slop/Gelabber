// Puts the clothes on that the client chose. It runs before the first paint with those of the last visit,
// so it is a plain script in the head, and `dom.js` calls the same function later.
{
  const root = document.documentElement
  globalThis.wear = (dress, language, keep = true, pair = []) => {
    const names = getComputedStyle(root).getPropertyValue('--lr-names').trim().split(' ')
    const hex = n => `#${n.toString(16).padStart(6, '0')}`, put = (name, value) => value ? root.style.setProperty(name, value) : root.style.removeProperty(name)
    names.forEach((name, i) => { put(`--lr-${name}`, dress.colors[i] === undefined ? '' : hex(dress.colors[i])); put(`--ls-${name}`, dress.side[i] === undefined ? '' : hex(dress.side[i])) })
    const { size, dense, read, stripes } = dress, stripe = of => stripes.find(s => s.of === of)
    for (const [of, name] of [['bg', '--lr-fill-bg'], ['panel', '--lr-fill-panel'], ['accent', '--lr-fill-accent'], ['side', '--ls-fill-panel']]) {
      const s = stripe(of)
      put(name, s && `linear-gradient(${s.angle}deg, ${hex(s.from)}, ${hex(s.to)})`)
    }
    // A person who chose larger text in the browser keeps it, and this comes on top.
    put('font-size', size === 1000 ? '' : `${size / 10}%`)
    put('--lr-dense', dense ? `${dense / 16}rem` : '')
    put('--lr-read', read && read !== 1000 ? `${read / 1000}` : '')
    root.dataset.theme = dress.dark ? 'dark' : 'light'
    root.dataset.corners = dress.corners
    root.toggleAttribute('data-apart', dress.side.length > 0)
    root.toggleAttribute('data-still', dress.still)
    root.toggleAttribute('data-calm', dress.calm)
    if (language) root.lang = language
    root.dataset.icon = dress.icon
    document.querySelector('link[rel=icon]')?.setAttribute('href', `/icons/icon-${dress.icon === 'amber' ? '' : `${dress.icon}-`}192.png`)
    document.querySelector('meta[name=theme-color]')?.setAttribute('content', getComputedStyle(root).getPropertyValue('--lr-bg'))
    if (keep) try { localStorage.setItem('dress', JSON.stringify([dress, language, pair])) } catch {}
  }
  root.lang = navigator.languages.find(l => /^(de|en)(-|$)/i.test(l))?.slice(0, 2).toLowerCase() ?? 'en'
  // The device may have turned dark or light since then.
  const night = matchMedia('(prefers-color-scheme: dark)')
  globalThis.wearLast = () => { try { const [dress, language, pair] = JSON.parse(localStorage.getItem('dress')); wear(pair?.[+night.matches] ?? dress, language, false) } catch {} }
  wearLast()
}
