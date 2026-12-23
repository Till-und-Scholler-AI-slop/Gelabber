// The client with made-up people, for the page that visitors see first. It keeps nothing and reads nothing kept.
import { start } from '/dom.js'
const german = new URLSearchParams(location.search).get('language') === 'de'
document.documentElement.lang = german ? 'de' : 'en'
const begin = { scene: 'talk', language: german ? 'de-DE' : 'en-GB', saved: [] }
await start(document.getElementById('app'), '/demo/demo.wasm', { begin })
