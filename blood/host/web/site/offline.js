// The page without a network stands at the address that somebody asked for. Loading it again therefore
// keeps an invite or a link to a channel.
const again = () => location.pathname === '/offline.html' ? location.replace('/') : location.reload()
document.querySelector('button').onclick = again
document.title = document.querySelector(`h2 .${document.documentElement.lang}`).textContent
addEventListener('online', again)
// With a network it is the server that does not answer, for example while it starts again.
const waits = [2, 5, 15, 30]
let tries = 0, left = waits[0]
const show = () => {
  document.querySelector('#down').hidden = !navigator.onLine
  document.querySelector('#away').hidden = navigator.onLine
  for (const b of document.querySelectorAll('#down b')) b.textContent = left
}
const look = async () => {
  try { if ((await fetch('/', { cache: 'no-store' })).ok) return again() } catch {}
  left = waits[tries = Math.min(tries + 1, waits.length - 1)]
  show()
}
show()
setInterval(() => {
  if (!navigator.onLine || left === 0) return show()
  left -= 1
  if (left === 0) look()
  show()
}, 1000)
// A phone may put the page to sleep and never say that the network is back.
document.addEventListener('visibilitychange', () => { if (!document.hidden && navigator.onLine) again() })
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', wearLast)
