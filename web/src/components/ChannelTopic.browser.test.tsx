// A channel's topic (GEL-186) in the real message pane, on a wide screen and
// on a phone.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/store.ts";
import { ChannelTopicDetails, ChannelTopicLine } from "./ChannelTopic.tsx";
import { DetailsTitle } from "./DetailsTitle.tsx";
import { MessagePane } from "./MessagePane.tsx";
import "../index.css";
import "./chat.css";

const BEA = "0190f7a2-0000-7000-8000-00000000000b";
const TOPIC = `Fragen an <@${BEA}>, @here und alles, was in dieser Runde sonst noch ansteht oder liegen blieb
Mehr im [Plan](https://example.org/plan)`;

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL) => {
      const { pathname } = new URL(String(input), location.href);
      const body = pathname.endsWith("/messages")
        ? { messages: [], has_more: false }
        : pathname.endsWith("/attachments")
          ? { files: [] }
          : [];
      return Promise.resolve(
        new Response(JSON.stringify(body), {
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
});

afterEach(() => {
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

/** `pane`: how much of the app is the message pane. */
function show(width: number, pane = width) {
  return render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <div
        style={{
          container: "app / inline-size",
          width,
        }}
      >
        <div
          style={{
            display: "flex",
            flexDirection: "column",
            width: pane,
            height: 600,
          }}
        >
          <MessagePane
            title={
              <>
                <h1>
                  <DetailsTitle name="allgemein" />
                </h1>
                <ChannelTopicLine topic={TOPIC} />
              </>
            }
            about={<ChannelTopicDetails topic={TOPIC} />}
            channelId="c1"
            channelName="allgemein"
            path="/servers/s1/c1"
            members={[{ id: BEA, name: "Bea" }]}
            canSend
            canReact
          />
        </div>
      </div>
    </QueryClientProvider>,
  );
}

const line = () => page.getByTitle("Ganzes Thema anzeigen");
const card = () => page.getByRole("dialog", { name: "Thema" });
const link = { name: "Plan" };

describe("a channel's topic", () => {
  it("shows its first line, cut before the name is", async () => {
    await page.viewport(1000, 700);
    await show(900);
    await expect
      .element(line())
      .toHaveTextContent(
        "Fragen an @Bea, @here und alles, was in dieser Runde sonst noch ansteht oder liegen blieb",
      );
    const cut = (element: Element) => element.scrollWidth > element.clientWidth;
    expect(cut(line().element())).toBe(true);
    // A fraction of a pixel too little already puts an ellipsis in the name.
    const name = page.getByRole("heading", { name: "allgemein" }).element();
    const text = document.createRange();
    text.selectNodeContents(name);
    const width = (of: Element | Range) => of.getBoundingClientRect().width;
    expect(width(name)).toBeGreaterThanOrEqual(width(text));
  });

  it("leaves out a line with no room for a word", async () => {
    await page.viewport(1000, 700);
    await show(900, 420);
    await expect
      .element(page.getByRole("heading", { name: "allgemein" }).first())
      .toBeVisible();
    await expect.element(line()).not.toBeVisible();
  });

  it("opens whole with Enter, with links that work", async () => {
    await page.viewport(1000, 700);
    await show(900);
    // The composer takes the focus once the history is there.
    await expect
      .element(page.getByRole("combobox", { name: "Nachricht an #allgemein" }))
      .toHaveFocus();
    (line().element() as HTMLElement).focus();
    await userEvent.keyboard("{Enter}");
    await expect
      .element(card().getByRole("link", link))
      .toHaveAttribute("href", "https://example.org/plan");
    await expect.element(card().getByText("@Bea")).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.element(card()).not.toBeInTheDocument();
    await expect.element(line()).toHaveFocus();
  });

  it("is in what the name opens on a phone, not in the header", async () => {
    await page.viewport(390, 700);
    await show(390);
    await page.getByRole("button", { name: "allgemein" }).click();
    const topic = page
      .getByRole("region", { name: "Details" })
      .getByRole("region", { name: "Thema" });
    await expect.element(topic.getByRole("link", link)).toBeVisible();
    await expect.element(line()).not.toBeVisible();
  });
});
