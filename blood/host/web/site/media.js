// The call in the system's media controls: its name on a locked screen, and a headset's buttons, which mute and
// hang up. It opens no device.

/** `tell` takes what the client should hear. */
export function media(tell) {
  const session = navigator.mediaSession
  const press = act => () => tell({ Desk: { 0: { Tray: { 0: act } } } })
  // A browser throws for an action that it does not know.
  const on = (action, does) => { try { session.setActionHandler(action, does) } catch {} }
  return {
    orders: {
      Named({ card }) {
        if (!session) return
        session.metadata = card && new MediaMetadata({ title: card.title, artist: card.place, artwork: [{ src: card.picture || '/icons/icon-512.png' }] })
        on('togglemicrophone', card && press('Mute'))
        on('hangup', card && press('Leave'))
        // Some browsers have a promise here, and it fails where the page has no microphone.
        try { session.setMicrophoneActive?.(!!card && !card.muted)?.catch(() => {}) } catch {}
      },
    },
  }
}
