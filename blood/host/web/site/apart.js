// A picture of a call in a window of its own, over other programs: a page of ours where the browser has
// that, or else the one that it gives to every video. `app.calls.apart` says when.

const paged = () => 'documentPictureInPicture' in window
const plain = () => !!document.pictureInPictureEnabled && 'requestPictureInPicture' in HTMLVideoElement.prototype && 'captureStream' in HTMLCanvasElement.prototype
/** How many windows there can be. */
export const windows = () => paged() || plain() ? 1 : 0

/** `gone` hears of a window that the person closed, or that did not open. `again` draws the pictures anew. */
export function apart({ gone, again }) {
  // `now` is what the client wants, `box` holds its picture.
  let now = null, box = null, page = null, video = null

  function put(w) {
    box = Object.assign(document.createElement('div'), { className: 'apart-shot' })
    box.dataset.stream = w.shot
    box.setAttribute('role', 'img')
    box.setAttribute('aria-label', w.name)
  }
  function shut() {
    const [p, v] = [page, video]
    now = box = page = video = null
    p?.close()
    if (!v) return
    if (document.pictureInPictureElement === v) document.exitPictureInPicture().catch(() => {})
    for (const t of v.srcObject?.getTracks() ?? []) t.stop()
    v.parentNode?.remove()
  }
  function lost(mine, failed) {
    if (now !== mine) return
    shut()
    again()
    gone(mine.key, failed)
  }

  async function open(w) {
    const mine = now = w
    if (paged()) {
      const p = await window.documentPictureInPicture.requestWindow({ width: 640, height: 360 })
      if (now !== mine) return void p.close()
      page = p
      p.document.documentElement.lang = document.documentElement.lang
      p.document.title = w.title
      for (const href of ['/base.css', '/look.css']) p.document.head.append(Object.assign(p.document.createElement('link'), { rel: 'stylesheet', href: new URL(href, location.origin).href }))
      put(w)
      const name = Object.assign(p.document.createElement('p'), { className: 'apart-name', textContent: w.name })
      const back = Object.assign(p.document.createElement('button'), { className: 'apart-back', type: 'button', textContent: w.back })
      back.onclick = () => lost(now, false)
      p.document.body.className = 'apart'
      p.document.body.append(box, name, back)
      p.addEventListener('pagehide', () => { if (page === p) lost(now, false) })
      return again()
    }
    // The window of a video shows no canvas, but a video can show what a canvas draws. It has no sound.
    const room = Object.assign(document.createElement('div'), { className: 'apart-room' })
    const v = video = Object.assign(document.createElement('video'), { muted: true, playsInline: true })
    put(w)
    room.append(box, v)
    document.body.append(room)
    new MutationObserver(take).observe(box, { childList: true })
    again()
    take()
    await v.play()
    if (now !== mine) return
    await v.requestPictureInPicture()
    if (now !== mine) return void document.exitPictureInPicture().catch(() => {})
    v.addEventListener('leavepictureinpicture', () => { if (video === v) lost(now, false) })
  }

  // The call puts a new canvas into the box when it starts anew.
  function take() {
    const canvas = box?.querySelector('canvas')
    if (!video || !canvas || video.from === canvas) return
    video.from = canvas
    for (const t of video.srcObject?.getTracks() ?? []) t.stop()
    video.srcObject = canvas.captureStream()
    video.play().catch(() => {})
  }

  return {
    boxes: () => box ? [box] : [],
    want([w]) {
      if (!w) { shut(); return again() }
      if (now?.key === w.key) {
        now = w
        if (box) { box.dataset.stream = w.shot; box.setAttribute('aria-label', w.name) }
        if (page) {
          page.document.title = w.title
          page.document.querySelector('.apart-name').textContent = w.name
          page.document.querySelector('.apart-back').textContent = w.back
        }
        return again()
      }
      shut()
      open(w).catch(() => lost(w, true))
    },
  }
}
