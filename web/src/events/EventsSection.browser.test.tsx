// The events of a server's overview and their notices (GEL-280) against a
// server that keeps them.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

const seams = vi.hoisted(() => ({
  navigate: vi.fn(() => Promise.resolve()),
  joinCall: vi.fn(),
  notification: vi.fn(async () => "none"),
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => seams.navigate,
}));
vi.mock("../voice/joinChannel.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../voice/joinChannel.ts")>()),
  joinCall: seams.joinCall,
}));
vi.mock("../pwa/notifications.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../pwa/notifications.ts")>()),
  showMessageNotification: seams.notification,
}));

import { useSession } from "../auth/session.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { MessageToasts } from "../components/MessageToasts.tsx";
import { clearToasts } from "../components/toasts.ts";
import { Toasts } from "../components/Toasts.tsx";
import { localDateTime } from "../lib/localDateTime.ts";
import { resetMessageToastsForTests } from "../messages/toasts.ts";
import type { ServerDetail } from "../servers/types.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { getGateway } from "../ws/client.ts";
import type { AccountFrame } from "../ws/protocol.ts";
import type { EventPlan, ServerEvent } from "./api.ts";
import { EventsSection } from "./EventsSection.tsx";
import { useEventNoticeBridge } from "./notices.ts";
import "../theme/startup.ts";
import "../index.css";
import "../pages/overview.css";

const HOUR = 3_600_000;
const inHours = (hours: number) =>
  new Date(Date.now() + hours * HOUR).toISOString();
const ada = { id: "u1", name: "Ada", avatar_url: null };
const bea = { id: "u2", name: "Bea", avatar_url: null };

const event = (more: Partial<ServerEvent> = {}): ServerEvent => ({
  id: "e1",
  server_id: "s1",
  channel_id: "v1",
  title: "Spieleabend",
  description: "Bringt Snacks mit.",
  starts_at: inHours(3),
  ends_at: null,
  creator: bea,
  editable: false,
  going: false,
  going_count: 1,
  people: [bea],
  ...more,
});

const serverOf = (permissions: string[]): ServerDetail =>
  ({
    id: "s1",
    name: "Runde",
    role: "member",
    permissions,
    categories: [],
    members: [],
    roles: [],
    emoji: [],
    channels: [
      { id: "t1", name: "allgemein", kind: "text" },
      { id: "v1", name: "Sofa", kind: "voice" },
      { id: "v2", name: "Werkstatt", kind: "voice" },
    ].map((channel) => ({
      ...channel,
      server_id: "s1",
      category_id: null,
      created_at: "2026-01-01T00:00:00Z",
      limited: false,
      role_ids: [],
      user_limit: null,
      audio_quality: "standard",
    })),
  }) as unknown as ServerDetail;
const member = serverOf(["join_voice"]);
const manager = serverOf(["join_voice", "manage_channels"]);

/** What the server has; `null` for a v0.31 server, without the route. */
let events: ServerEvent[] | null;
let refusal: { status: number; body: unknown } | null;
let sent: { method: string; path: string; body: EventPlan | null }[];

function answer(
  method: string,
  path: string,
  plan: EventPlan | null,
): [unknown, number?] {
  if (path === "/api/servers/s1/events" && method === "GET")
    return events ? [{ events }] : [{ error: "not_found" }, 404];
  if (!path.includes("/events")) return [[]];
  sent.push({ method, path, body: plan });
  if (refusal) return [refusal.body, refusal.status];
  const known = events!.find((row) => path.includes(row.id));
  if (path.endsWith("/going")) {
    const going = method === "PUT";
    known!.going = going;
    known!.people = going ? [bea, ada] : [bea];
    known!.going_count = known!.people.length;
    return [known];
  }
  if (method === "DELETE") {
    events = events!.filter((row) => row !== known);
    return [null];
  }
  const saved = event({
    ...known,
    ...plan!,
    id: known?.id ?? "e2",
    editable: true,
  });
  events = [...events!.filter((row) => row !== known), saved];
  return [saved, known ? 200 : 201];
}

beforeEach(() => {
  events = [];
  refusal = null;
  sent = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init: RequestInit = {}) => {
      const [body, status = 200] = answer(
        init.method ?? "GET",
        new URL(String(input), location.href).pathname,
        init.body ? (JSON.parse(String(init.body)) as EventPlan) : null,
      );
      return body === null
        ? new Response(null, { status: 204 })
        : new Response(JSON.stringify(body), {
            status,
            headers: { "Content-Type": "application/json" },
          });
    }),
  );
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Ada", email: "ada@example.test" } as never,
  });
});
afterEach(() => {
  clearToasts();
  resetMessageToastsForTests();
  for (const seam of Object.values(seams)) seam.mockClear();
  useSession.setState({ status: "anonymous", user: null });
  vi.unstubAllGlobals();
});

const mount = (server: ServerDetail) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <EventsSection server={server} />
      <ConfirmHost />
      <Toasts>{null}</Toasts>
    </QueryClientProvider>,
  );
const section = () => page.getByRole("region", { name: "Events" });
const row = (name: string) =>
  section().getByRole("listitem", { name, exact: true });
const button = (name: string) =>
  section().getByRole("button", { name, exact: true });
const dialog = (name: string) => page.getByRole("dialog", { name });

describe("the events of the overview", () => {
  it("shows what is planned, where, from whom and who is going", async () => {
    events = [event()];
    await mount(member);
    const shown = row("Spieleabend");
    await expect.element(shown).toBeVisible();
    for (const text of ["Sofa", "von Bea", "Bringt Snacks mit.", "1 dabei"])
      await expect.element(shown.getByText(text)).toBeVisible();
    // Nothing to change, and nothing to join before it begins.
    await expect.element(button("Dabei")).toBeVisible();
    for (const name of ["Event erstellen", "Bearbeiten", "Beitreten"])
      expect(button(name).elements()).toHaveLength(0);
  });

  it("is not there without events for a member, and offers one to a manager", async () => {
    const screen = await mount(member);
    await expect
      .poll(() => vi.mocked(fetch).mock.calls.length)
      .toBeGreaterThan(0);
    expect(section().elements()).toHaveLength(0);
    await screen.unmount();
    await mount(manager);
    await expect
      .element(section().getByText("Es ist kein Event geplant."))
      .toBeVisible();
    await expect.element(button("Event erstellen")).toBeVisible();
  });

  it("is hidden on a v0.31 server", async () => {
    events = null;
    await mount(manager);
    await expect
      .poll(() => vi.mocked(fetch).mock.results.length)
      .toBeGreaterThan(0);
    await vi.mocked(fetch).mock.results[0]!.value;
    expect(section().elements()).toHaveLength(0);
  });

  it("marks me as going and takes it back", async () => {
    events = [event()];
    await mount(member);
    await button("Dabei").click();
    await expect
      .element(button("Dabei"))
      .toHaveAttribute("aria-pressed", "true");
    await expect.element(section().getByText("2 dabei")).toBeVisible();
    await button("Dabei").click();
    await expect.element(section().getByText("1 dabei")).toBeVisible();
    expect(sent.map(({ method, path }) => `${method} ${path}`)).toEqual([
      "PUT /api/events/e1/going",
      "DELETE /api/events/e1/going",
    ]);
  });

  it("undoes the mark when it could not be saved", async () => {
    events = [event()];
    refusal = { status: 500, body: { error: "internal" } };
    await mount(member);
    await button("Dabei").click();
    await expect.poll(() => sent.length).toBe(1);
    await expect
      .element(button("Dabei"))
      .toHaveAttribute("aria-pressed", "false");
    await expect.element(section().getByText("1 dabei")).toBeVisible();
  });

  it("leads into the voice channel once it began, and is gone when over", async () => {
    events = [
      event({ id: "e0", title: "Vorbei", starts_at: inHours(-2.1) }),
      event({ starts_at: inHours(-1) }),
    ];
    await mount(member);
    await expect.element(row("Spieleabend").getByText("Läuft")).toBeVisible();
    expect(row("Vorbei").elements()).toHaveLength(0);
    await button("Beitreten").click();
    expect(seams.joinCall).toHaveBeenCalledWith({
      serverId: "s1",
      channelId: "v1",
      channelName: "Sofa",
    });
  });

  it("changes at the start itself, not with the next minute", async () => {
    events = [event({ starts_at: new Date(Date.now() + 1_500).toISOString() })];
    await mount(member);
    await expect
      .element(row("Spieleabend").getByText("Läuft"), { timeout: 10_000 })
      .toBeVisible();
  });
});

describe("the event dialog", () => {
  it("creates an event with its times in UTC", async () => {
    await mount(manager);
    await button("Event erstellen").click();
    const form = dialog("Event erstellen");
    const start = new Date(Date.now() + 48 * HOUR);
    start.setSeconds(0, 0);
    const end = new Date(start.getTime() + 2 * HOUR);
    await form.getByLabelText("Titel").fill("  Filmabend ");
    await form.getByLabelText("Beginn").fill(localDateTime(start));
    await form.getByLabelText("Ende (optional)").fill(localDateTime(end));
    // Only voice channels.
    const select = form.getByLabelText("Sprachkanal");
    expect(
      [...(select.element() as HTMLSelectElement).options].map(
        (option) => option.text,
      ),
    ).toEqual(["Sofa", "Werkstatt"]);
    await select.selectOptions("Werkstatt");
    await form.getByRole("button", { name: "Event erstellen" }).click();
    await expect.element(row("Filmabend")).toBeVisible();
    await expect.element(form).not.toBeInTheDocument();
    expect(sent).toEqual([
      {
        method: "POST",
        path: "/api/servers/s1/events",
        body: {
          title: "Filmabend",
          description: "",
          channel_id: "v2",
          starts_at: start.toISOString(),
          ends_at: end.toISOString(),
        },
      },
    ]);
  });

  it("asks for a title and an end after the start before it sends", async () => {
    await mount(manager);
    await button("Event erstellen").click();
    const form = dialog("Event erstellen");
    await form
      .getByLabelText("Ende (optional)")
      .fill(localDateTime(new Date(Date.now() - HOUR)));
    await form.getByRole("button", { name: "Event erstellen" }).click();
    await expect
      .element(form.getByLabelText("Titel"))
      .toHaveAttribute("aria-invalid", "true");
    await expect
      .element(
        form.getByText(
          "Das Ende muss nach dem Beginn und in der Zukunft liegen.",
        ),
      )
      .toBeVisible();
    expect(sent).toEqual([]);
  });

  it("shows what the server refuses at its field", async () => {
    refusal = {
      status: 422,
      body: { error: "validation", fields: { starts_at: "too_soon" } },
    };
    await mount(manager);
    await button("Event erstellen").click();
    const form = dialog("Event erstellen");
    await form.getByLabelText("Titel").fill("Filmabend");
    await form.getByRole("button", { name: "Event erstellen" }).click();
    await expect
      .element(form.getByText("Der Beginn muss in der Zukunft liegen."))
      .toBeVisible();
  });

  it("changes a title without moving a start that has seconds", async () => {
    const starts_at = new Date(Date.now() + 3 * HOUR + 1234).toISOString();
    events = [event({ editable: true, starts_at })];
    await mount(member);
    await button("Bearbeiten").click();
    const form = dialog("Event bearbeiten");
    await form.getByLabelText("Titel").fill("Kochabend");
    await form.getByRole("button", { name: "Speichern" }).click();
    await expect.element(row("Kochabend")).toBeVisible();
    expect(sent[0]).toMatchObject({
      method: "PUT",
      path: "/api/events/e1",
      body: { title: "Kochabend", starts_at, ends_at: null },
    });
  });

  it("cancels an event after a question", async () => {
    events = [event({ editable: true })];
    await mount(manager);
    await button("Bearbeiten").click();
    await dialog("Event bearbeiten")
      .getByRole("button", { name: "Event absagen" })
      .click();
    expect(sent).toEqual([]);
    await page
      .getByRole("alertdialog", { name: "Event absagen?" })
      .getByRole("button", { name: "Event absagen" })
      .click();
    await expect
      .element(section().getByText("Es ist kein Event geplant."))
      .toBeVisible();
    expect(sent.map(({ method, path }) => `${method} ${path}`)).toEqual([
      "DELETE /api/events/e1",
    ]);
  });
});

describe("a notice about an event", () => {
  let hear: (frame: AccountFrame) => void;
  const notice = (more: object = {}): AccountFrame => ({
    op: "ev",
    n: {
      id: "n1",
      k: "started",
      event: "e1",
      server: "s1",
      channel: "v1",
      title: "Spieleabend",
      server_name: "Runde",
      voice: "Sofa",
      starts_at: new Date().toISOString(),
      at: new Date().toISOString(),
      ...more,
    },
  });
  const Bridge = () => {
    useEventNoticeBridge();
    return <MessageToasts />;
  };

  beforeEach(async () => {
    vi.spyOn(getGateway(), "onAccount").mockImplementation((listener) => {
      hear = listener;
      return () => {};
    });
    // The page is behind another window, where a system notification shows.
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    useMediaSettings.setState({ messageToasts: true, desktopNotify: true });
    await render(
      <QueryClientProvider client={new QueryClient()}>
        <Bridge />
      </QueryClientProvider>,
    );
  });
  afterEach(() => vi.restoreAllMocks());

  it("joins the voice channel from the popup of a start", async () => {
    hear(notice());
    await expect.element(page.getByText("Spieleabend beginnt")).toBeVisible();
    expect(seams.notification).toHaveBeenCalledOnce();
    await page.getByRole("button", { name: "Beitreten" }).click();
    expect(seams.joinCall).toHaveBeenCalledWith({
      serverId: "s1",
      channelId: "v1",
      channelName: "Sofa",
    });
    expect(seams.navigate).toHaveBeenCalledWith({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: "s1", channelId: "v1" },
    });
  });

  it("keeps the system notification back while the server is muted", async () => {
    hear(notice({ q: true }));
    await expect.element(page.getByText("Spieleabend beginnt")).toBeVisible();
    expect(seams.notification).not.toHaveBeenCalled();
  });

  it("leads to the overview when the event was cancelled", async () => {
    hear(notice({ k: "cancelled" }));
    await expect
      .element(page.getByText("Spieleabend wurde abgesagt"))
      .toBeVisible();
    expect(
      page.getByRole("button", { name: "Beitreten" }).elements(),
    ).toHaveLength(0);
  });
});
