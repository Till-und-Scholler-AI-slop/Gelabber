import { start } from './dom.js'
start(document.getElementById('app'), '/app.wasm').then(app => { window.gelabber = app }, error => {
  console.error(error)
  const german = navigator.language.startsWith('de')
  const p = document.createElement('p'), b = document.createElement('button')
  p.textContent = german ? 'Gelabber konnte nicht geladen werden.' : 'Gelabber could not be loaded.'
  b.textContent = german ? 'Neu laden' : 'Reload'
  b.onclick = () => location.reload()
  document.body.replaceChildren(p, b)
})
