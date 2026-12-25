// The pictures of a call on the page: our own camera and Live, and who is shown in which box.
// `app/base/call_fx.blood` says what the client asks for and hears.

const NO = { NotFoundError: 'NotFound', DevicesNotFoundError: 'NotFound', NotAllowedError: 'Blocked', SecurityError: 'Blocked', NotReadableError: 'Busy', AbortError: 'Busy', OverconstrainedError: 'Quality' }
// From this width on a box gets the large picture.
const LARGE = 400
const FIRST_PICTURE = 5000
const STILL_SIDE = 640, STILL_BYTES = 102_400

const track = stream => stream.getVideoTracks()[0]
const shut = stream => { for (const t of stream?.getTracks() ?? []) { t.onended = null; t.stop() } }
const SYNTHETIC = { width: 1280, height: 720, fps: 30 }
const wide = lines => Math.round(lines * 8 / 9) * 2

/** Waits until a stream has shown something. */
async function first(stream) {
  const video = Object.assign(document.createElement('video'), { muted: true, playsInline: true, srcObject: stream })
  try {
    await Promise.race([video.play(), new Promise((_, no) => setTimeout(() => no(Error('no picture')), FIRST_PICTURE))])
  } finally { video.srcObject = null }
}

/** `tell` takes `app.base.CallTold`, `synthetic` is what a test wants in place of devices. */
export function pictures(tell, synthetic) {
  const shown = new Map(), devices = navigator.mediaDevices
  let call = null, settings = {}, watched = [], camera = null, live = null, veil = null, turn = 0, liveTurn = 0
  const kit = () => import('/calls/calls.js')
  const shot = (stream, more) => { const { width = 0, height = 0, frameRate = 0 } = track(stream).getSettings(); return { width, height, rate: Math.round(frameRate), ...more } }

  // ---- boxes ---------------------------------------------------------------------------------
  const source = name => name.split(' ')[1], seat = name => Number(name.split(' ')[0])
  const size = el => el.clientWidth >= LARGE ? 'Large' : 'Small'

  // Some browsers play nothing, not even without sound, before somebody has pressed something.
  let standing = false
  const stand = on => { if (on !== standing) { standing = on; tell({ Standing: { on } }) } }
  const play = video => { video.play().then(() => stand(false), e => { if (e.name === 'NotAllowedError') stand(true) }) }

  // A canvas can be handed to another thread only once, so every box gets a fresh one.
  function fill(el, name) {
    if (seat(name) === 0) {
      const own = source(name) === 'Camera' ? camera : live
      if (!own?.stream) return void el.replaceChildren()
      const cloth = source(name) === 'Camera' && (call?.veil ?? veil)
      if (cloth) {
        const canvas = document.createElement('canvas'), away = canvas.transferControlToOffscreen()
        cloth.postMessage(['Canvas', { canvas: away }], [away])
        el.replaceChildren(canvas)
      } else {
        const video = Object.assign(document.createElement('video'), { muted: true, playsInline: true, srcObject: new MediaStream([track(own.stream)]) })
        el.replaceChildren(video)
        play(video)
      }
      // Whoever sees themselves expects a mirror; the others get the picture as it is.
      el.firstChild.style.transform = source(name) === 'Camera' ? 'scaleX(-1)' : ''
    } else if (call) {
      const canvas = document.createElement('canvas')
      el.replaceChildren(canvas)
      call.show(seat(name), source(name), size(el), canvas)
    }
  }
  const boxes = new ResizeObserver(all => {
    for (const { target } of all) {
      const box = shown.get(target)
      if (!box || seat(box.name) === 0 || box.size === size(target)) continue
      box.size = size(target)
      call?.show(seat(box.name), source(box.name), box.size)
    }
  })

  // What is received although no box shows it: a Live that goes on under another page.
  const asked = new Set()
  function ask() {
    const now = new Map()
    for (const { name, size } of shown.values()) if (seat(name) !== 0) now.set(name, size)
    for (const n of watched) if (!now.has(`${n} Live`)) now.set(`${n} Live`, 'Small')
    for (const name of asked) if (!now.has(name)) { asked.delete(name); call?.show(seat(name), source(name), 'Off') }
    for (const [name, size] of now) {
      if (asked.has(name)) continue
      asked.add(name)
      if (![...shown.values()].some(b => b.name === name)) call?.show(seat(name), source(name), size)
    }
  }

  /** The boxes that are on the page now. */
  function look(els) {
    const now = new Set(els)
    for (const el of shown.keys()) if (!now.has(el)) { shown.delete(el); boxes.unobserve(el) }
    for (const el of els) {
      const name = el.dataset.stream
      if (shown.get(el)?.name === name) continue
      if (!shown.has(el)) boxes.observe(el)
      shown.set(el, { name, size: size(el) })
      fill(el, name)
    }
    ask()
  }
  const again = which => { for (const [el, { name }] of shown) if (which(name)) fill(el, name) }
  const mirror = () => again(name => name === '0 Camera')

  // ---- the own camera ------------------------------------------------------------------------
  const told = why => tell({ Camera: { shows: camera?.shows ?? null, why: why ?? null } })

  function dark() { veil?.terminate(); veil = null; shut(camera?.stream); camera = null }

  // Before the call has the camera, a thread of its own puts the background behind the person.
  async function dress() {
    veil?.terminate()
    veil = null
    if (!camera?.stream || camera.air || (settings.background ?? 'Off') === 'Off') return mirror()
    const mine = camera, { Call } = await kit()
    if (camera !== mine || mine.air) return
    veil = Call.veiled(mine.stream, settings.background, why => over(why))
    mirror()
  }
  function over(why) { dark(); mirror(); told(`Effect${why}`) }

  // The call stops the tracks that it has, and our picture may outlive a call.
  const onAir = () => call.share('Camera', new MediaStream([track(camera.stream).clone()]), camera.shows.rate || 30, settings.background ?? 'Off')

  async function Camera({ want, air }) {
    const mine = ++turn
    if (!want) {
      call?.stopSharing('Camera')
      return dark()
    }
    if (synthetic) {
      camera = { shows: { width: 1280, height: 720, rate: 30, sound: 'Off', echoes: false }, air }
      if (air) call?.pretend('Camera', SYNTHETIC)
      return told()
    }
    const key = JSON.stringify(want)
    let why
    if (camera?.key !== key) {
      let stream
      try {
        const { constraints } = await kit()
        stream = await devices.getUserMedia(await constraints('camera', { device: want.device, width: wide(want.lines ?? 720), height: want.lines ?? 720, fps: want.rate ?? 30 }))
      } catch (e) { return void (mine === turn && told(NO[e.name] ?? 'Broken')) }
      if (mine !== turn) return shut(stream)
      if (want.lines && track(stream).getSettings().height < want.lines) why = 'Quality'
      if (camera?.air) call?.stopSharing('Camera')
      dark()
      camera = { stream, key, shows: shot(stream, { sound: 'Off', echoes: false }), air: false }
      track(stream).onended = () => { if (camera?.stream !== stream) return; call?.stopSharing('Camera'); dark(); mirror(); told('Gone') }
      devices.enumerateDevices().then(all => tell({ Cameras: { cameras: all.filter(d => d.kind === 'videoinput').map(d => ({ kind: 'Camera', key: d.deviceId, name: d.label, preferred: false })) } }), () => {})
    }
    if (air && !camera.air && call) {
      veil?.terminate()
      veil = null
      camera.air = true
      onAir()
      mirror()
    } else dress()
    told(why)
  }

  // ---- the own Live --------------------------------------------------------------------------
  const liveTold = why => tell({ Live: { shows: live?.shows ?? null, why: why ?? null } })

  function shows(stream, sound) {
    const ears = stream.getAudioTracks()[0], { displaySurface } = track(stream).getSettings()
    const kept = devices.getSupportedConstraints().restrictOwnAudio
    return shot(stream, { sound: !sound ? 'Off' : !ears ? 'NotGiven' : ears.readyState === 'ended' ? 'Ended' : 'On', echoes: Boolean(sound && ears && displaySurface === 'monitor' && !kept) })
  }

  function goLive() {
    const { stream, fps } = live
    call.share('Live', stream, fps)
    call.sound?.live(stream)
    track(stream).onended = () => { if (live?.stream !== stream) return; call?.stopSharing('Live'); live = null; liveTold('Gone') }
  }

  async function Live({ want, pick }) {
    const mine = ++liveTurn
    if (!want) { call?.stopSharing('Live'); shut(live?.stream); live = null; return }
    const size = { width: wide(want.lines ?? 1080), height: want.lines ?? 1080, fps: want.rate ?? 30 }
    if (synthetic) {
      live = { shows: { width: size.width, height: size.height, rate: size.fps, sound: 'Off', echoes: false } }
      live.size = size
      call?.pretend('Live', size)
      return liveTold()
    }
    if (!pick) {
      if (!live) return
      for (const t of live.stream.getAudioTracks()) t.enabled = want.sound
      live.shows = shows(live.stream, want.sound)
      try {
        const { video } = await (await kit()).constraints('screen', { ...size, sound: false })
        await track(live.stream).applyConstraints(video)
        live.shows = shows(live.stream, want.sound)
        live.fps = size.fps
        call?.offer('Live', live.stream, size.fps)
        liveTold()
      } catch { liveTold('NextTime') }
      return
    }
    let stream
    try {
      const { constraints } = await kit()
      stream = await devices.getDisplayMedia(await constraints('screen', { ...size, sound: want.sound, spares: !!devices.getSupportedConstraints().restrictOwnAudio }))
      // Viewers go from one picture to the next and never see an end.
      if (live) await first(stream)
    } catch (e) {
      shut(stream)
      return void (mine === liveTurn && liveTold(e.name !== 'NotAllowedError' ? 'Broken' : /system/i.test(e.message) ? 'Blocked' : 'Cancelled'))
    }
    if (mine !== liveTurn || !call) return shut(stream)
    shut(live?.stream)
    live = { stream, shows: shows(stream, want.sound), fps: size.fps }
    goLive()
    for (const t of stream.getAudioTracks()) t.onended = () => { if (live?.stream === stream) { live.shows.sound = 'Ended'; liveTold() } }
    again(name => name === '0 Live')
    liveTold()
  }

  // ---- the still picture ---------------------------------------------------------------------
  // For members outside the call. JPEG knows no size, so the quality goes down until it fits.
  async function Still() {
    const mine = live
    if (!mine) return
    const video = mine.stream && Object.assign(document.createElement('video'), { muted: true, playsInline: true, srcObject: new MediaStream([track(mine.stream)]) })
    try {
      if (video) await Promise.race([video.play(), new Promise((_, no) => setTimeout(() => no(Error('no picture')), FIRST_PICTURE))])
      const { width, height } = video ? { width: video.videoWidth, height: video.videoHeight } : mine.shows
      const part = Math.min(1, STILL_SIDE / Math.max(width, height))
      const canvas = Object.assign(document.createElement('canvas'), { width: Math.max(1, Math.floor(width * part)), height: Math.max(1, Math.floor(height * part)) })
      const pen = canvas.getContext('2d')
      if (video) pen.drawImage(video, 0, 0, canvas.width, canvas.height)
      else { pen.fillStyle = '#3b6ea5'; pen.fillRect(0, 0, canvas.width, canvas.height); pen.fillStyle = '#f2c14e'; pen.fillRect(40, 40, 200, 120) }
      for (const quality of [.8, .6, .4, .2]) {
        const jpeg = await new Promise(done => canvas.toBlob(done, 'image/jpeg', quality))
        if (!jpeg || jpeg.size > STILL_BYTES) continue
        const text = await new Promise(done => { const r = new FileReader(); r.onload = () => done(r.result); r.readAsDataURL(jpeg) })
        if (live === mine) tell({ Still: { jpeg: text.slice(text.indexOf(',') + 1) } })
        return
      }
    } catch { /* The next minute brings another one. */ } finally { if (video) video.srcObject = null }
  }

  // Shows and receives everything through the call that is there now.
  function attach() {
    asked.clear()
    call.look(settings)
    again(name => seat(name) !== 0)
    ask()
  }

  return {
    look,
    orders: {
      Still,
      Camera, Live,
      Watch({ seats }) { watched = seats; ask() },
      StartPictures() { for (const el of shown.keys()) { const video = el.querySelector('video'); if (video) play(video) } },
      Prefer({ seat, keep }) { call?.prefer(seat, keep) },
      Reload({ seat, source }) {
        call?.show(seat, source, 'Off')
        again(name => name === `${seat} ${source}`)
      },
      Look({ settings: s }) {
        const old = settings.background ?? 'Off'
        settings = s
        call?.look(s)
        if (old !== (s.background ?? 'Off') && camera?.stream) { if (!camera.air) dress(); else mirror() }
      },
    },
    /** For a client that takes the call over. A camera that only its person saw in a dialog is closed: the dialog is gone. */
    resume() {
      if (camera?.air) told()
      else if (camera) { turn++; dark() }
      if (live) liveTold()
    },
    /** Another call, or none. */
    join(next) {
      call = next
      if (!next) { asked.clear(); watched = []; Live({}); return Camera({}) }
      attach()
    },
    /** The same call with another engine: what we show goes on. */
    revive(next) {
      call = next
      attach()
      if (synthetic) {
        if (camera?.air) next.pretend('Camera', SYNTHETIC)
        if (live) next.pretend('Live', live.size)
        return
      }
      if (camera?.air) { onAir(); mirror() }
      if (live) goLive()
    },
    /** What the call itself says about pictures. */
    heard(name, { seat, source, what, why }) {
      if (name === 'Seen') tell({ Seen: { seat, source, on: true } })
      if (name === 'Blank') tell({ Seen: { seat, source, on: false } })
      if (name === 'Trouble' && what === 'background') { over(why); return true }
    },
  }
}
