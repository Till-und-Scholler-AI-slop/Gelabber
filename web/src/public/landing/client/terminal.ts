// The terminal of the self-hosting part (Host.tsx): types its commands,
// starts the containers one after another as Docker does, and then brings
// up the browser window (`data-up`). It runs once when it comes into view
// and again whenever the visitor wants.

const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const KEY_MS = 22;
const LINE_MS = 130;
const THINK_MS = 420;
/** How long the containers take one by one; real ones need longer. */
const TASK_MS = [90, 90, 90, 420, 260, 110, 110, 240, 130, 380, 260, 200];
/** A finger scrolls past faster than a wheel, so a phone waits less. */
const phone = matchMedia("(max-width: 759px)");
const PHONE_PACE = 0.45;

const pause = (ms: number) =>
  new Promise<void>((resolve) =>
    setTimeout(resolve, phone.matches ? ms * PHONE_PACE : ms),
  );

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
  const tasks = start.filter((line) => line.matches("[data-task]"));
  const done = screen.querySelector<HTMLElement>("[data-done]");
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

  const finish = () => {
    for (const task of tasks) task.toggleAttribute("data-pending", false);
    if (done) done.textContent = String(tasks.length);
    root.toggleAttribute("data-up", true);
  };
  const toEnd = () => {
    if (screen) screen.scrollTop = screen.scrollHeight;
  };

  /** All containers at once, then each one ready in its turn. */
  async function startAll(mine: number) {
    if (done) done.textContent = "0";
    for (const task of tasks) {
      task.toggleAttribute("data-pending", true);
      task.hidden = false;
    }
    toEnd();
    for (const [i, task] of tasks.entries()) {
      await pause(TASK_MS[i % TASK_MS.length]);
      if (mine !== run) return;
      task.toggleAttribute("data-pending", false);
      if (done) done.textContent = String(i + 1);
    }
  }

  async function play(lines: HTMLElement[]) {
    const mine = ++run;
    root.toggleAttribute("data-up", !lines.includes(tasks[0]));
    for (const line of lines) {
      line.hidden = true;
      const typed = line.querySelector("kbd");
      if (typed) typed.textContent = texts.get(line) ?? "";
    }
    if (reduced.matches) {
      for (const line of lines) line.hidden = false;
      finish();
      return;
    }
    waiting?.toggleAttribute("hidden", true);
    for (const line of lines) {
      if (line === tasks[0]) await startAll(mine);
      if (mine !== run) return;
      if (tasks.includes(line)) continue;
      const typed = line.querySelector("kbd");
      line.hidden = false;
      toEnd();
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
    toEnd();
    root.toggleAttribute("data-up", true);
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
    finish();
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
    { threshold: phone.matches ? 0.2 : 0.45 },
  );
  if (reduced.matches) return;
  // Until then it waits at its first prompt.
  for (const line of start) line.hidden = line !== start[0];
  const typed = start[0].querySelector("kbd");
  if (typed) typed.textContent = "";
  start[0].toggleAttribute("data-typing", true);
  waiting.hidden = true;
  root.toggleAttribute("data-up", false);
  watcher.observe(root);
}
