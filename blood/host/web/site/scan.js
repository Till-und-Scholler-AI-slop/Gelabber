// Reads a QR code with the camera, in the browsers that bring a reader for it.
const EVERY = 250

export const scans = () => !!globalThis.BarcodeDetector && !!navigator.mediaDevices?.getUserMedia

/** Shows the camera's picture until there is a code in it. Empty when the person shut it; throws without a camera. */
export async function scan(title, shut) {
  const reader = new BarcodeDetector({ formats: ['qr_code'] })
  const box = document.createElement('dialog'), video = document.createElement('video'), end = document.createElement('button')
  box.className = 'scan'; box.setAttribute('aria-label', title)
  video.muted = video.playsInline = true
  end.textContent = shut; end.className = 'quiet'
  box.append(video, end)
  let open = true
  box.onclose = () => { open = false }
  end.onclick = () => box.close()
  document.body.append(box)
  box.showModal()
  let stream
  try {
    stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: 'environment' } })
    video.srcObject = stream
    await video.play()
    while (open) {
      const [code] = await reader.detect(video).catch(() => [])
      if (code) return code.rawValue
      await new Promise(done => setTimeout(done, EVERY))
    }
    return ''
  } finally {
    for (const t of stream?.getTracks() ?? []) t.stop()
    box.remove()
  }
}
