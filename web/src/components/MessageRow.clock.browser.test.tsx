// The time beside a grouped message on either clock (GEL-260).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ContextType } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: () => new Promise(() => {}),
}));

import "../index.css";
import "./chat.css";
import { setLocale, setTimeFormat } from "../i18n/locale.ts";
import type { Message } from "../messages/types.ts";
import { Bookmarking } from "./messagePaneContext.ts";
import { MessageRow } from "./MessageRow.tsx";

/** The tests run without Tailwind: the utilities that lay out a row. */
const TAILWIND = `
  .flex { display: flex; }
  .items-start { align-items: flex-start; }
  .gap-3 { gap: 12px; }
  .min-w-0 { min-width: 0; }
  .flex-1 { flex: 1 1 0%; }
  .sr-only { position: absolute; }
`;

const message: Message = {
  id: "m1",
  channel_id: "c1",
  author: { id: "u2", name: "Bea", avatar_url: null },
  content: "Bis gleich",
  // The widest time there is: "12:59 PM".
  created_at: new Date(2026, 10, 27, 12, 59).toISOString(),
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
};

const saved = {
  marks: new Map([["m1", { message_id: "m1", remind_at: null }]]),
  save: () => {},
  remove: () => {},
  remind: () => {},
} as unknown as NonNullable<ContextType<typeof Bookmarking>>;

async function messageRow(continued = true, display = "cozy") {
  const { container } = await render(
    <QueryClientProvider client={new QueryClient()}>
      <style>{TAILWIND}</style>
      <Bookmarking.Provider value={saved}>
        <div data-message-display={display}>
          <MessageRow
            message={message}
            continued={continued}
            mine={false}
            canSend
            canReact
            canDelete={false}
            onEdit={() => {}}
            onDelete={() => {}}
          />
        </div>
      </Bookmarking.Provider>
    </QueryClientProvider>,
  );
  await document.fonts.ready;
  const row = container.querySelector<HTMLElement>(".lr-message-row")!;
  return { row, time: row.querySelector("time")! };
}

afterEach(async () => {
  setTimeFormat("auto");
  setLocale("de", { persist: false });
  await page.viewport(1280, 800);
});

it.each([1280, 390])(
  "a grouped row is equally tall on both clocks, its time inside it (%i px)",
  async (width) => {
    await page.viewport(width, 700);
    const { row, time } = await messageRow();
    const height = () => row.getBoundingClientRect().height;
    const day = height();
    expect(time.textContent).toBe("12:59");

    setTimeFormat("h12");
    await expect.poll(() => time.textContent).toBe("12:59 PM");
    expect(height()).toBe(day);
    const box = time.getBoundingClientRect();
    expect(box.left).toBeGreaterThanOrEqual(row.getBoundingClientRect().left);
    expect(box.right).toBeLessThan(
      row.querySelector(".lr-message-text")!.getBoundingClientRect().left,
    );
  },
);

it.each([
  ["cozy", true, 1280],
  ["cozy", true, 390],
  ["compact", true, 1280],
  ["compact", false, 1280],
  ["compact", false, 390],
] as const)(
  "the saved mark is between a 12-hour time and the text (%s, grouped: %s, %i px)",
  async (display, continued, width) => {
    await page.viewport(width, 700);
    setTimeFormat("h12");
    const { row, time } = await messageRow(continued, display);
    const mark = row
      .querySelector(".lr-message-saved")!
      .getBoundingClientRect();
    const clock = time.getBoundingClientRect();
    expect(clock.left).toBeGreaterThanOrEqual(0);
    expect(mark.left).toBeGreaterThanOrEqual(clock.right);
    expect(mark.right).toBeLessThanOrEqual(
      row
        .querySelector(continued ? ".lr-message-text" : ".lr-message-author")!
        .getBoundingClientRect().left,
    );
  },
);
