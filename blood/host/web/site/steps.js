// The history of the browser. Each entry knows the address it came from, so that closing something and going
// back are the same step, and its number, so that a step can be taken back.

export const here = () => location.pathname + location.search + location.hash
const number = () => history.state?.step ?? 0
let now = number(), returns = false

export function step(path) {
  history.pushState({ from: here(), step: now + 1 }, '', path)
  now++
}

/** Another address for the same entry. */
export const turn = path => history.replaceState(history.state, '', path)

export function back(to) { if (history.state?.from === to) history.back(); else if (to !== here()) step(to) }

/**
 * `went` hears of each step the person takes in the browser. While something lies over the page, going back
 * means closing that: the page stays where it was, and `close` hears of it.
 */
export function steps({ covered, close, went }) {
  addEventListener('popstate', () => {
    const by = now - number()
    if (returns) { returns = false; close(); return }
    // A step within the same entry, such as a part of the page behind a #, has nothing to take back.
    if (by && covered()) { returns = true; history.go(by); return }
    now = number()
    went(here())
  })
}
