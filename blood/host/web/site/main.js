import { start } from './dom.js'
import { ToSystem, tells } from './install.js'
start(document.getElementById('app'), '/app.wasm', { carry: { ToSystem }, again: tells }).then(app => {
  window.gelabber = app
  tells(app.tell)
}, error => { console.error(error); broken() })
