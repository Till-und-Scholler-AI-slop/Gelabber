import { start } from '/dom.js'
const want = new URLSearchParams(location.search)
const page = new DOMParser().parseFromString(await (await fetch('/')).text(), 'text/html')
document.querySelector('svg').replaceWith(document.adoptNode(page.querySelector('svg')))
const begin = { scene: want.get('scene') ?? 'talk' }
if (want.has('coarse')) begin.coarse = true
await document.fonts.ready
const app = await start(document.getElementById('app'), '/demo.wasm', { begin })
window.demo = { ...app, steps: JSON.parse(app.read('app_steps')) }
