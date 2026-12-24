// The player and the recorder of the page: carries out `app/base/sound_fx.blood`, and looks after the
// films in messages.

const WHY = { NotAllowedError: 'Blocked', SecurityError: 'Blocked', NotFoundError: 'NoMicrophone', OverconstrainedError: 'NoMicrophone', NotReadableError: 'NoMicrophone', AbortError: 'NoMicrophone' }
const kept = { get: () => { try { return JSON.parse(localStorage.getItem('g.film')) ?? {} } catch { return {} } }, set: v => { try { localStorage.setItem('g.film', JSON.stringify(v)) } catch {} } }

/** Recordings use Opus wherever the browser can; Safari before 18.4 only writes AAC. */
const TYPES = [['audio/webm;codecs=opus', 'webm'], ['audio/ogg;codecs=opus', 'ogg'], ['audio/mp4', 'm4a']]

/** What we ask a microphone for. Never "all" for the echo: it would make the browser record the system's sound. */
export const wanted = microphone => ({ audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true, ...(microphone && { deviceId: { ideal: microphone } }) } })

/**
 * `tell` takes what the client should hear, `keep` takes a recording and answers the name under which it
 * can be uploaded. `machine` stands in for the browser's devices in a test.
 */
export function sounds({ root, tell, keep, machine = {} }) {
  const { Player = Audio, Recorder = globalThis.MediaRecorder, open = c => navigator.mediaDevices.getUserMedia(c), listen = loudness } = machine
  const player = told => tell({ Player: { told } })

  // ---- one sound at a time -----------------------------------------------------------------
  // `goal` is where the client wants it, in seconds: a file that is still on its way forgets it.
  let now = null, el = null, goal = 0
  const at = () => now && player({ At: { path: now, ms: Math.round(el.currentTime * 1000), of_ms: Number.isFinite(el.duration) ? Math.round(el.duration * 1000) : 0 } })
  function made() {
    if (el) return el
    el = new Player()
    el.preload = 'auto'
    el.addEventListener('timeupdate', () => { if (!el.paused) at() })
    el.addEventListener('loadedmetadata', () => { if (Math.abs(el.currentTime - goal) > .5) el.currentTime = goal; at() })
    el.addEventListener('ended', () => { const path = now; now = null; if (path) player({ Ended: { path } }) })
    el.addEventListener('error', () => { const path = now; now = null; if (path) player({ Failed: { path } }) })
    return el
  }
  function silence() { if (now && !el.paused) { el.pause(); player({ Paused: { path: now } }) } }
  const play = {
    Play({ path, at_ms, speaker }) {
      made()
      pauseFilms()
      if (now !== path) { now = path; el.src = path }
      el.currentTime = goal = at_ms / 1000
      el.setSinkId?.(speaker).catch(() => {})
      // A newer order ends this promise with an error, which is not a broken file.
      el.play().catch(e => { if (e.name === 'NotAllowedError') player({ Paused: { path } }) })
    },
    Pause() { el?.pause() },
    Go({ at_ms }) { if (now) el.currentTime = goal = at_ms / 1000 },
    End() { now = null; if (el) { el.pause(); el.removeAttribute('src'); el.load() } },
  }

  // ---- films -------------------------------------------------------------------------------
  const films = () => root.querySelectorAll('video[controls]')
  function pauseFilms(but) { for (const f of films()) if (f !== but) f.pause() }
  root.addEventListener('play', e => { if (e.target.matches('video[controls]')) { silence(); pauseFilms(e.target) } }, true)
  root.addEventListener('volumechange', e => {
    if (!e.target.matches('video[controls]')) return
    const { volume, muted } = e.target
    kept.set({ volume, muted })
    for (const f of films()) if (f !== e.target && (f.volume !== volume || f.muted !== muted)) { f.volume = volume; f.muted = muted }
  }, true)
  root.addEventListener('error', e => { if (e.target.matches('video[controls]')) player({ Failed: { path: e.target.getAttribute('src') } }) }, true)
  /** Makes a `video` one that a person plays. `runs`: they have pressed play already. */
  function film(el, rate, runs) {
    if (!el.controls) {
      const { volume = 1, muted = false } = kept.get()
      el.autoplay = runs; el.controls = true; el.preload = 'metadata'; el.volume = volume; el.muted = muted
      // The speed is one choice for all films, with a button of its own.
      el.setAttribute('controlslist', 'noplaybackrate')
    }
    el.defaultPlaybackRate = el.playbackRate = rate / 100
  }

  // ---- recording ---------------------------------------------------------------------------
  let turn = 0, tape = null
  const recorder = told => tell({ Recorder: { told } })
  function drop() {
    turn++
    const t = tape
    tape = null
    if (!t) return
    t.quiet()
    t.r.ondataavailable = t.r.onstop = t.r.onerror = null
    if (t.r.state !== 'inactive') t.r.stop()
    t.stream.getTracks().forEach(x => x.stop())
  }
  const record = {
    async Start({ microphone }) {
      drop()
      const mine = turn
      let stream
      try {
        if (!Recorder || !machine.open && !navigator.mediaDevices) throw Object.assign(Error(), { name: '' })
        stream = await open(wanted(microphone))
        // The person may have changed their mind while the browser asked them.
        if (mine !== turn) { stream.getTracks().forEach(x => x.stop()); return }
        const [mimeType, end] = TYPES.find(([t]) => Recorder.isTypeSupported(t)) ?? ['', 'webm']
        const r = new Recorder(stream, { ...(mimeType && { mimeType }), audioBitsPerSecond: 48000 }), parts = []
        const began = performance.now()
        tape = { r, stream, quiet: listen(stream, level => recorder({ Loud: { level } })) }
        r.ondataavailable = e => { if (e.data.size) parts.push(e.data) }
        r.onerror = () => { drop(); recorder({ No: { why: 'Broken' } }) }
        r.onstop = () => {
          const ms = Math.round(performance.now() - began), type = (r.mimeType || mimeType || 'audio/webm').split(';')[0]
          const file = keep(new File(parts, `voice.${end}`, { type }))
          drop()
          recorder({ Done: { file, ms } })
        }
        // A microphone that is pulled out ends the recording; what was said is kept.
        stream.getTracks()[0].onended = () => { if (r.state !== 'inactive') r.stop() }
        r.start()
        recorder('Runs')
      } catch (e) {
        stream?.getTracks().forEach(x => x.stop())
        if (mine === turn) { drop(); recorder({ No: { why: WHY[e.name] ?? 'Broken' } }) }
      }
    },
    Stop() { if (tape && tape.r.state !== 'inactive') tape.r.stop() },
    Drop: drop,
  }
  const run = (orders, order) => { const [name] = typeof order === 'string' ? [order] : Object.keys(order); return orders[name](order[name] ?? {}) }
  return { film, Player: ({ order }) => run(play, order), Recorder: ({ order }) => run(record, order) }
}

/** Tells every tenth of a second how loud `stream` was, 0 to 100, until the function it answers is called. */
function loudness(stream, hear) {
  const c = new AudioContext(), a = c.createAnalyser(), from = c.createMediaStreamSource(stream)
  a.fftSize = 4096
  from.connect(a)
  const wave = new Float32Array(a.fftSize)
  const timer = setInterval(() => { a.getFloatTimeDomainData(wave); hear(level(wave)) }, 100)
  return () => { clearInterval(timer); from.disconnect(); c.close() }
}
/** From -50 dB, a quiet room, to 0. */
export function level(wave) {
  let sum = 0
  for (const x of wave) sum += x * x
  return Math.round(Math.max(0, Math.min(1, (20 * Math.log10(Math.sqrt(sum / wave.length) + 1e-9) + 50) / 40)) * 100)
}
