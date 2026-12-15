// The terminal of the self-hosting part (Host.tsx): types its commands and
// prints what they answer, once when it comes into view and again whenever
// the visitor wants.

const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const KEY_MS = 22;
const LINE_MS = 130;
const THINK_MS = 420;

const pause = (ms: number) =>
  new Promise<void>((resolve) => setTimeout(resolve, ms));

export function terminal(root: HTMLElement) {
  const screen = root.querySelector<HTMLElement>("[data-screen]");
  const waiting = root.querySelector<HTMLElement>("[data-waiting]");
  const copy = root.querySelector<HTMLElement>("[data-copy]");
  if (!screen || !waiting || !copy) return;
  const all = [
    ...screen.querySelectorAll<HTMLElement>("[data-command], [data-output]"),
  ];
  const isMemory = (line: HTMLElement) =>
    line.matches("[data-memory-command], [data-memory-output]");
  const start = all.filter((line) => !isMemory(line));
  const stats = all.filter(isMemory);
  const commands = start
    .filter((line) => line.matches("[data-command]"))
    .map((line) => line.querySelector("kbd")?.textContent ?? "");
  const texts = new Map(
    all.map((line) => {
      const typed = line.querySelector("kbd");
      return [line, typed?.textContent ?? ""];
    }),
  );
  /** Counts the runs, so a new one ends the one before. */
  let run = 0;

  async function play(lines: HTMLElement[]) {
    const mine = ++run;
    for (const line of lines) {
      line.hidden = true;
      const typed = line.querySelector("kbd");
      if (typed) typed.textContent = texts.get(line) ?? "";
    }
    if (reduced.matches) {
      for (const line of lines) line.hidden = false;
      return;
    }
    waiting?.toggleAttribute("hidden", true);
    for (const line of lines) {
      const typed = line.querySelector("kbd");
      line.hidden = false;
      if (screen) screen.scrollTop = screen.scrollHeight;
      if (!typed) {
        await pause(LINE_MS);
        if (mine !== run) return;
        continue;
      }
      const text = texts.get(line) ?? "";
      line.toggleAttribute("data-typing", true);
      for (let i = 0; i <= text.length; i++) {
        typed.textContent = text.slice(0, i);
        await pause(KEY_MS);
        if (mine !== run) break;
      }
      line.toggleAttribute("data-typing", false);
      if (mine !== run) return;
      await pause(THINK_MS);
      if (mine !== run) return;
    }
    waiting?.toggleAttribute("hidden", false);
    if (screen) screen.scrollTop = screen.scrollHeight;
  }

  root.querySelector("[data-run]")?.addEventListener("click", () => {
    for (const line of stats) line.hidden = true;
    void play(start);
  });
  root.querySelector("[data-run-memory]")?.addEventListener("click", () => {
    // A start cut short is shown as finished.
    for (const line of start) {
      line.hidden = false;
      const typed = line.querySelector("kbd");
      if (typed) typed.textContent = texts.get(line) ?? "";
    }
    void play(stats);
  });
  copy.addEventListener("click", () => {
    void navigator.clipboard.writeText(commands.join("\n")).then(() => {
      copy.toggleAttribute("data-copied", true);
      setTimeout(() => copy.toggleAttribute("data-copied", false), 1600);
    });
  });

  const watcher = new IntersectionObserver(
    ([entry]) => {
      if (!entry.isIntersecting) return;
      watcher.disconnect();
      void play(start);
    },
    { threshold: 0.55 },
  );
  if (!reduced.matches) watcher.observe(root);
}
