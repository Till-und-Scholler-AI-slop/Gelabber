// The page without a network stands at the address that somebody asked for. Loading it again therefore
// keeps an invite or a link to a channel.
const again = () => location.pathname === '/offline.html' ? location.replace('/') : location.reload()
document.querySelector('button').onclick = again
document.title = document.querySelector(`h2 .${document.documentElement.lang}`).textContent
addEventListener('online', again)
// A phone may put the page to sleep and never say that the network is back.
document.addEventListener('visibilitychange', () => { if (!document.hidden && navigator.onLine) again() })
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', wearLast)
