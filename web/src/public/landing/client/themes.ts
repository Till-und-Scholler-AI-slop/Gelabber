// Choosing a theme for the landing page: the light-dark button in the bar
// and the fourteen swatches. early.ts applies the choice on the next visit.

const KEY = "gelabber.landing.theme";
const root = document.documentElement;

function mark(theme: string | undefined) {
  for (const button of document.querySelectorAll<HTMLElement>(
    "[data-theme-button]",
  ))
    button.ariaPressed = String(button.dataset.themeButton === theme);
}

/** Puts the page into a theme. The new colours spread from `from`, where
 * the browser can do that and the visitor has nothing against motion. */
function choose(theme: string, from: Element) {
  const apply = () => {
    root.dataset.theme = theme;
    mark(theme);
  };
  try {
    localStorage.setItem(KEY, theme);
  } catch {
    // Then the choice lasts as long as the page.
  }
  if (
    !document.startViewTransition ||
    matchMedia("(prefers-reduced-motion: reduce)").matches
  ) {
    apply();
    return;
  }
  const box = from.getBoundingClientRect();
  const x = box.left + box.width / 2;
  const y = box.top + box.height / 2;
  const radius = Math.hypot(
    Math.max(x, innerWidth - x),
    Math.max(y, innerHeight - y),
  );
  const transition = document.startViewTransition(apply);
  transition.ready
    .then(() =>
      root.animate(
        {
          clipPath: [
            `circle(0 at ${x}px ${y}px)`,
            `circle(${radius}px at ${x}px ${y}px)`,
          ],
        },
        {
          duration: 620,
          easing: "cubic-bezier(0.3, 0, 0.1, 1)",
          pseudoElement: "::view-transition-new(root)",
        },
      ),
    )
    // Another choice cut this one short; its colours are applied anyway.
    .catch(() => {});
}

const isLight = () => getComputedStyle(root).colorScheme === "light";

export function themes() {
  mark(root.dataset.theme ?? (isLight() ? "light" : "dark"));
  document
    .querySelector("[data-scheme-button]")
    ?.addEventListener("click", (event) =>
      choose(isLight() ? "dark" : "light", event.currentTarget as Element),
    );
  for (const button of document.querySelectorAll<HTMLElement>(
    "[data-theme-button]",
  ))
    button.addEventListener("click", () =>
      choose(button.dataset.themeButton ?? "dark", button),
    );
}
