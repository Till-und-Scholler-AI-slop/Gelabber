// Self-hosted interactive enhancement for the Gelabber Tokyo Night landing
// page (GEL-535):
// - Tokyo Night (dark default) / Tokyo Night Day (light) theme toggle + OS sync
// - Live #Sofa voice-room Grid / Focus view switcher and stream tile focus
// - Subtle 2.5D depth response on ambient glow & app frame (honoring
//   prefers-reduced-motion)
// - Docker Compose copy-to-clipboard button and active section nav tracking

type Theme = "light" | "dark";

const THEME_STORAGE_KEY = "gelabber-site-theme";

function readQuery(): {
  themeOverride: Theme | null;
  reducedMotion: boolean;
} {
  const params = new URLSearchParams(window.location.search);
  const rawTheme = params.get("theme");
  const themeOverride: Theme | null =
    rawTheme === "light" || rawTheme === "dark" ? rawTheme : null;
  return {
    themeOverride,
    reducedMotion:
      params.get("reducedMotion") === "1" ||
      window.matchMedia("(prefers-reduced-motion: reduce)").matches,
  };
}

function resolveInitialTheme(override: Theme | null): Theme {
  if (override) return override;
  try {
    const saved = window.localStorage.getItem(THEME_STORAGE_KEY);
    if (saved === "light" || saved === "dark") return saved;
  } catch {
    // Private browsing or disabled storage: fall back to OS preference.
  }
  return window.matchMedia("(prefers-color-scheme: light)").matches
    ? "light"
    : "dark";
}

function applyTheme(theme: Theme, persist: boolean): void {
  document.documentElement.setAttribute("data-theme", theme);
  if (persist) {
    try {
      window.localStorage.setItem(THEME_STORAGE_KEY, theme);
    } catch {
      // Ignore storage failures.
    }
  }
  for (const btn of document.querySelectorAll<HTMLButtonElement>(
    "[data-theme-toggle]",
  )) {
    const nextTheme: Theme = theme === "dark" ? "light" : "dark";
    const textEl = btn.querySelector<HTMLElement>("[data-theme-label]");
    const label =
      nextTheme === "light"
        ? (btn.dataset.labelLight ?? "Light")
        : (btn.dataset.labelDark ?? "Dark");
    if (textEl) textEl.textContent = label;
    btn.setAttribute(
      "aria-label",
      nextTheme === "light"
        ? (btn.dataset.ariaToLight ?? label)
        : (btn.dataset.ariaToDark ?? label),
    );
    btn.setAttribute("aria-pressed", theme === "dark" ? "true" : "false");
  }
}

function initVoiceRoomDemo(reducedMotion: boolean): void {
  const frame = document.querySelector<HTMLElement>("[data-watch-frame]");
  if (!frame) return;

  const grid = frame.querySelector<HTMLElement>("[data-room-grid]");
  const viewButtons = frame.querySelectorAll<HTMLButtonElement>(
    "[data-room-view]",
  );
  const streamTiles = frame.querySelectorAll<HTMLButtonElement>(
    "[data-stream-tile]",
  );

  let settleTimer: number | null = null;
  const triggerSettle = () => {
    if (reducedMotion || !grid) return;
    grid.classList.remove("is-settling");
    void grid.offsetWidth;
    grid.classList.add("is-settling");
    if (settleTimer !== null) window.clearTimeout(settleTimer);
    settleTimer = window.setTimeout(() => {
      grid.classList.remove("is-settling");
    }, 240);
  };

  const setView = (view: "grid" | "focus") => {
    frame.dataset.view = view;
    for (const btn of viewButtons) {
      const active = btn.dataset.roomView === view;
      btn.classList.toggle("is-active", active);
      btn.setAttribute("aria-pressed", active ? "true" : "false");
    }
    triggerSettle();
  };

  for (const btn of viewButtons) {
    btn.addEventListener("click", () => {
      const next = btn.dataset.roomView === "focus" ? "focus" : "grid";
      setView(next);
    });
  }

  for (const tile of streamTiles) {
    tile.addEventListener("click", () => {
      const id = tile.dataset.streamTile;
      if (!id) return;
      if (frame.dataset.view === "focus" && frame.dataset.focused === id) {
        setView("grid");
      } else {
        frame.dataset.focused = id;
        setView("focus");
      }
    });
  }
}

function initCopyButton(): void {
  const copyBtn = document.querySelector<HTMLButtonElement>(
    "[data-copy-commands]",
  );
  const codeEl = document.querySelector<HTMLElement>("[data-self-host-code]");
  if (!copyBtn || !codeEl) return;

  let resetTimer: number | null = null;
  copyBtn.addEventListener("click", () => {
    const text = codeEl.textContent ?? "";
    void navigator.clipboard?.writeText(text).then(() => {
      copyBtn.textContent = copyBtn.dataset.labelCopied ?? "Copied";
      copyBtn.classList.add("is-copied");
      if (resetTimer !== null) window.clearTimeout(resetTimer);
      resetTimer = window.setTimeout(() => {
        copyBtn.textContent = copyBtn.dataset.labelDefault ?? "Copy";
        copyBtn.classList.remove("is-copied");
      }, 1800);
    });
  });
}

function initSectionTracking(): void {
  const links = new Map<string, HTMLAnchorElement>();
  for (const link of document.querySelectorAll<HTMLAnchorElement>(
    "[data-nav-link]",
  )) {
    const key = link.dataset.navLink;
    if (key) links.set(key, link);
  }
  const sections = document.querySelectorAll<HTMLElement>("[data-section]");
  if (!sections.length || !links.size || !("IntersectionObserver" in window)) {
    return;
  }

  const observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        const id = (entry.target as HTMLElement).dataset.section;
        if (!id) continue;
        for (const [key, link] of links) {
          link.classList.toggle("is-active", key === id);
        }
      }
    },
    { rootMargin: "-30% 0px -55% 0px", threshold: 0 },
  );

  for (const section of sections) observer.observe(section);
}

function initSubtleDepth(reducedMotion: boolean): void {
  if (reducedMotion || !window.matchMedia("(pointer: fine)").matches) return;
  const glow = document.querySelector<HTMLElement>("[data-parallax-glow]");
  if (!glow) return;

  let targetX = 0;
  let targetY = 0;
  let curX = 0;
  let curY = 0;
  let rafId = 0;

  const tick = () => {
    rafId = 0;
    curX += (targetX - curX) * 0.1;
    curY += (targetY - curY) * 0.1;
    glow.style.transform = `translate3d(${curX.toFixed(1)}px, ${curY.toFixed(1)}px, 0)`;
    if (Math.abs(targetX - curX) > 0.2 || Math.abs(targetY - curY) > 0.2) {
      rafId = window.requestAnimationFrame(tick);
    }
  };

  window.addEventListener(
    "pointermove",
    (ev) => {
      targetX = (ev.clientX / Math.max(1, window.innerWidth) - 0.5) * 48;
      targetY = (ev.clientY / Math.max(1, window.innerHeight) - 0.5) * 32;
      if (!rafId) rafId = window.requestAnimationFrame(tick);
    },
    { passive: true },
  );
}

function init(): void {
  const qa = readQuery();
  let currentTheme = resolveInitialTheme(qa.themeOverride);
  applyTheme(currentTheme, false);

  if (!qa.themeOverride) {
    const mql = window.matchMedia("(prefers-color-scheme: light)");
    mql.addEventListener("change", (ev) => {
      try {
        if (window.localStorage.getItem(THEME_STORAGE_KEY)) return;
      } catch {
        // Proceed with system update.
      }
      currentTheme = ev.matches ? "light" : "dark";
      applyTheme(currentTheme, false);
    });
  }

  for (const btn of document.querySelectorAll<HTMLButtonElement>(
    "[data-theme-toggle]",
  )) {
    btn.addEventListener("click", () => {
      currentTheme = currentTheme === "dark" ? "light" : "dark";
      applyTheme(currentTheme, true);
    });
  }

  initVoiceRoomDemo(qa.reducedMotion);
  initCopyButton();
  initSectionTracking();
  initSubtleDepth(qa.reducedMotion);
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", init, { once: true });
} else {
  init();
}
