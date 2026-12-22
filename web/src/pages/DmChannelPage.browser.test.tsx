// GEL-324: the peer's profile in a column beside a direct message, where a
// server's member list sits. The real page and queries, the pane reduced
// to its header and a composer.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

const route = vi.hoisted(() => ({ channelId: "d1" }));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useParams: () => route,
  useNavigate: () => () => Promise.resolve(),
}));
vi.mock("../components/MessagePane.tsx", () => ({
  MessagePane: (props: { title: ReactNode; actions?: ReactNode }) => (
    <>
      <header>
        {props.title}
        {props.actions}
      </header>
      <textarea aria-label="Nachricht" />
    </>
  ),
}));
vi.mock("../components/TypingBar.tsx", () => ({ TypingBar: () => null }));
vi.mock("../ws/useLive.ts", () => ({ useTypingInput: () => ({}) }));

import "../index.css";
import "../components/chat.css";
import { scopeGeneration } from "../auth/scope.ts";
import type { PublicProfile } from "../auth/types.ts";
import { useSession } from "../auth/store.ts";
import { blockKeys } from "../blocks/queries.ts";
import { toggleDmProfile } from "../components/memberPanelState.ts";
import { dmKeys } from "../dms/queries.ts";
import type { DirectMessage } from "../dms/types.ts";
import { friendKeys } from "../friends/queries.ts";
import { DmChannelPage } from "./DmChannelPage.tsx";

const created_at = "2026-12-01T00:00:00Z";
const dm = (id: string, peer: string): DirectMessage => ({
  id,
  kind: "dm",
  created_at,
  peer: { id: peer.toLowerCase(), name: peer, avatar_url: null },
});
const card = (
  id: string,
  extra: Partial<PublicProfile> = {},
): PublicProfile => ({
  id,
  name: id === "bea" ? "Bea" : "Cleo",
  username: id,
  avatar_url: null,
  created_at,
  deactivated: false,
  can_message: true,
  can_friend: true,
  friends_since: null,
  mutual_servers: { items: [], more: 0 },
  mutual_friends: { items: [], more: 0 },
  operator: false,
  server_profile: null,
  ...extra,
});

let client: QueryClient;
let profileFails: boolean;
const toggle = () => page.getByRole("button", { name: "Profilspalte" });
const column = () => page.getByRole("complementary", { name: "Profil" });

function key<T>(of: (user: string, generation: number) => T): T {
  return of("lena", scopeGeneration());
}

function show(channelId: string) {
  route.channelId = channelId;
  return render(
    <QueryClientProvider client={client}>
      <div style={{ display: "flex", height: 600 }}>
        <DmChannelPage />
      </div>
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  localStorage.clear();
  profileFails = false;
  useSession.setState({
    status: "authenticated",
    user: {
      id: "lena",
      email: "lena@example.com",
      name: "Lena",
      username: "lena",
      username_chosen: true,
      avatar_url: null,
      created_at,
      locale: "de",
    },
  });
  client = new QueryClient({
    defaultOptions: { queries: { retryDelay: 0 } },
  });
  const dms = [dm("d1", "Bea"), dm("d2", "Cleo")];
  client.setQueryData(key(dmKeys.list), dms);
  for (const row of dms)
    client.setQueryData(
      key((u, g) => dmKeys.detail(u, g, row.id)),
      row,
    );
  client.setQueryData(key(blockKeys.list), []);
  client.setQueryData(key(friendKeys.list), {
    friends: [],
    incoming: [],
    outgoing: [],
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL) => {
      const path = new URL(String(input), location.href).pathname;
      const user = /^\/api\/users\/(\w+)$/.exec(path)?.[1];
      if (user && profileFails)
        return Promise.resolve(
          new Response(JSON.stringify({ code: "internal" }), { status: 500 }),
        );
      const body = user ? card(user, { bio: "Baut Brücken." }) : [];
      return Promise.resolve(
        new Response(JSON.stringify(body), {
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
});

afterEach(() => {
  if (localStorage.getItem("gelabber.dms.profileOpen") === "1")
    toggleDmProfile();
  vi.unstubAllGlobals();
  useSession.setState({ status: "unknown", user: null });
});

describe("the profile column next to a direct message", () => {
  it("shows the peer's card beside the messages, remembered for every conversation", async () => {
    const first = await show("d1");
    await expect.element(toggle()).toHaveAttribute("aria-pressed", "false");
    await expect
      .element(toggle())
      .toHaveAttribute("title", "Profil einblenden");
    await expect.poll(() => column().query()).toBeNull();

    await toggle().click();
    await expect.element(toggle()).toHaveAttribute("aria-pressed", "true");
    await expect
      .element(toggle())
      .toHaveAttribute("title", "Profil ausblenden");
    await expect
      .element(column().getByRole("heading", { name: "Bea" }))
      .toBeVisible();
    await expect.element(column().getByText("Baut Brücken.")).toBeVisible();
    await expect
      .element(column().getByRole("button", { name: "Blockieren" }))
      .toBeVisible();
    // Beside the messages, not over them, and without "Schließen".
    await expect.element(page.getByLabelText("Nachricht")).toBeVisible();
    expect(page.getByRole("dialog").elements()).toHaveLength(0);
    expect(
      column().getByRole("button", { name: "Schließen" }).elements(),
    ).toHaveLength(0);

    // Another conversation, mounted anew, opens with it.
    await first.unmount();
    await show("d2");
    await expect
      .element(column().getByRole("heading", { name: "Cleo" }))
      .toBeVisible();
    expect(localStorage.getItem("gelabber.dms.profileOpen")).toBe("1");

    await toggle().click();
    await expect.poll(() => column().query()).toBeNull();
    expect(localStorage.getItem("gelabber.dms.profileOpen")).toBe("0");
  });

  it("takes the header avatar's click while open, instead of the dialog", async () => {
    await show("d1");
    const avatar = page.getByRole("button", { name: "Profil von Bea" });
    await avatar.click();
    await expect.element(page.getByRole("dialog")).toBeVisible();
    await page.getByRole("button", { name: "Schließen" }).last().click();
    await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();

    await toggle().click();
    await avatar.click();
    await expect.element(column()).toHaveFocus();
    expect(page.getByRole("dialog").elements()).toHaveLength(0);
  });

  it("has no toggle or column once the peer deleted their account", async () => {
    toggleDmProfile();
    await show("d1");
    await expect.element(column()).toBeVisible();

    client.setQueryData(
      key((u, g) => dmKeys.detail(u, g, "d1")),
      {
        ...dm("d1", "Bea"),
        peer: { id: "bea", name: "", avatar_url: null, deleted: true },
      },
    );
    await expect.element(column()).not.toBeInTheDocument();
    await expect.element(toggle()).not.toBeInTheDocument();
  });

  it("follows a block without a reload", async () => {
    toggleDmProfile();
    await show("d1");
    await expect
      .element(column().getByRole("button", { name: "Blockieren" }))
      .toBeVisible();
    client.setQueryData(key(blockKeys.list), [
      { id: "bea", name: "Bea", avatar_url: null, created_at },
    ]);
    await expect
      .element(column().getByRole("button", { name: "Blockierung aufheben" }))
      .toBeVisible();
  });

  it("keeps the known name and offers to try again when the card fails", async () => {
    profileFails = true;
    toggleDmProfile();
    await show("d1");
    const retry = column().getByRole("button", { name: "Erneut versuchen" });
    await expect.element(retry).toBeVisible();
    await expect
      .element(column().getByRole("heading", { name: "Bea" }))
      .toBeVisible();

    profileFails = false;
    await retry.click();
    await expect.element(column().getByText("Baut Brücken.")).toBeVisible();
    await expect.element(retry).not.toBeInTheDocument();
  });

  it("is a drawer, not remembered, between phone and wide widths, and hidden on phones", async () => {
    await page.viewport(1000, 800);
    try {
      await show("d1");
      await toggle().click();
      await expect
        .element(page.getByRole("dialog", { name: "Profil" }))
        .toBeVisible();
      await expect
        .element(column().getByRole("heading", { name: "Bea" }))
        .toBeVisible();
      expect(localStorage.getItem("gelabber.dms.profileOpen")).toBeNull();
      await page.getByRole("button", { name: "Profil schließen" }).click();
      await expect.poll(() => column().query()).toBeNull();

      await page.viewport(700, 800);
      await expect
        .element(
          page.getByRole("button", {
            name: "Profilspalte",
            includeHidden: true,
          }),
        )
        .not.toBeVisible();
    } finally {
      await page.viewport(1280, 800);
    }
  });
});
