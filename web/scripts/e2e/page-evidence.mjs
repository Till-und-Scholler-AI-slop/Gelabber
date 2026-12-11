/* global window, document, performance, PerformanceObserver */
import { deadlineProbe } from "./native-evaluate.mjs";

function observeLongTasks() {
  if (!PerformanceObserver.supportedEntryTypes?.includes("longtask"))
    return false;
  const tasks = { count: 0, totalMs: 0, maxMs: 0, lastEndMs: null };
  window.__e2eLongTasks = tasks;
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) {
      tasks.count += 1;
      tasks.totalMs += entry.duration;
      tasks.maxMs = Math.max(tasks.maxMs, entry.duration);
      tasks.lastEndMs = entry.startTime + entry.duration;
    }
  }).observe({ type: "longtask" });
  return true;
}

function pageState(selector) {
  const tasks = window.__e2eLongTasks;
  return {
    longTasks: tasks
      ? {
          count: tasks.count,
          totalMs: Math.round(tasks.totalMs),
          maxMs: Math.round(tasks.maxMs),
          sinceLastEndMs:
            tasks.lastEndMs === null
              ? null
              : Math.round(performance.now() - tasks.lastEndMs),
        }
      : null,
    selectorMatches: selector
      ? document.querySelectorAll(selector).length
      : null,
    elements: document.getElementsByTagName("*").length,
  };
}

/** Watches `page` from now on for what a stuck probe on it leaves behind
 * (GEL-555): a renderer crash, its long tasks, and whether a bare evaluate
 * still answers. `evidence()` never throws and waits at most `deadlineMs`. */
export async function watchPage(page, { selector, deadlineMs = 5_000 } = {}) {
  let crashedAt = null;
  const onCrash = () => (crashedAt ??= new Date().toISOString());
  page.on("crash", onCrash);
  const longTasksObserved = await deadlineProbe(
    () => page.evaluate(observeLongTasks),
    Date.now() + 2_000,
  ).catch(() => false);
  async function evidence() {
    const start = Date.now();
    const state = await deadlineProbe(
      () => page.evaluate(pageState, selector ?? null),
      start + deadlineMs,
    ).catch(() => null);
    return {
      crashedAt,
      closed: page.isClosed(),
      longTasksObserved,
      bareEvaluateAnswered: state !== null,
      bareEvaluateMs: Date.now() - start,
      ...state,
    };
  }
  return { evidence, stop: () => page.off("crash", onCrash) };
}
