// The look-up beside a conversation, in the real message pane.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { signIn } from "../auth/session.testing.ts";
import { useSession } from "../auth/store.ts";
import { MessagePane } from "./MessagePane.tsx";
import "../index.css";
import "./chat.css";

const shared = {
  message_id: "m1",
  author: { id: "u2", name: "Bea", avatar_url: null },
  created_at: "2026-12-19T08:00:00Z",
};
const file = (id: string, filename: string, content_type: string) => ({
  ...shared,
  id,
  filename,
  content_type,
  size: 1,
});
const LISTS: Record<string, unknown> = {
  "attachments?kind=media": { files: [file("f1", "a.png", "image/png")] },
  "attachments?kind=files": { files: [file("f2", "b.pdf", "application/pdf")] },
  "links?": { links: [{ ...shared, url: "https://example.org/plan" }] },
};
let reads: string[];

beforeEach(() => {
  signIn("u1", "Ada");
  reads = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL) => {
      const { pathname, search } = new URL(String(input), location.href);
      const list = `${pathname.split("/").at(-1)}?${search.slice(1)}`;
      if (list in LISTS) reads.push(list);
      const body =
        LISTS[list] ??
        (pathname.endsWith("/messages")
          ? { messages: [], has_more: false }
          : pathname.endsWith("/pins")
            ? { pins: [], unseen: false }
            : []);
      return Promise.resolve(Response.json(body));
    }),
  );
});

afterEach(() => {
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

it("reads each list once for the overview, and again when it is opened whole", async () => {
  await page.viewport(1200, 700);
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <div style={{ container: "app / inline-size", width: 1100 }}>
        <div style={{ display: "flex", flexDirection: "column", height: 600 }}>
          <MessagePane
            title={<h1>allgemein</h1>}
            channelId="c1"
            channelName="allgemein"
            path="/servers/s1/c1"
            members={[]}
            canSend
            canReact
          />
        </div>
      </div>
    </QueryClientProvider>,
  );
  await page.getByRole("button", { name: "Suche", exact: true }).click();
  for (const name of ["Medien", "Dateien", "Links"])
    await expect.element(page.getByRole("region", { name })).toBeVisible();
  expect(reads.toSorted()).toEqual(Object.keys(LISTS).toSorted());

  await page.getByRole("tab", { name: "Links" }).click();
  await expect
    .element(page.getByRole("region", { name: "Medien" }))
    .not.toBeInTheDocument();
  await expect.poll(() => reads.at(-1)).toBe("links?");
  expect(reads).toHaveLength(4);
});
