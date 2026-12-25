// The client with made-up people, for the page that visitors see first. It keeps nothing and reads nothing kept.
import { start } from '/dom.js'
// Whoever tries a theme here has not chosen it for the app.
const dress = globalThis.wear
globalThis.wear = (look, language) => dress(look, language, false)
const german = new URLSearchParams(location.search).get('language') === 'de'
document.documentElement.lang = german ? 'de' : 'en'
// The made-up pictures have no file on the server.
const paint = i => { if (/\/api\/(files|invites)\//.test(i.src)) i.src = '/demo/see.svg' }
new MutationObserver(all => all.forEach(m => {
  if (m.target.tagName === 'IMG') paint(m.target)
  m.addedNodes.forEach(n => { if (n.tagName === 'IMG') paint(n); n.querySelectorAll?.('img').forEach(paint) })
})).observe(document.getElementById('app'), { subtree: true, childList: true, attributes: true, attributeFilter: ['src'] })
const begin = { scene: 'visit', language: german ? 'de-DE' : 'en-GB', saved: [] }
await start(document.getElementById('app'), '/demo/demo.wasm', { begin })
