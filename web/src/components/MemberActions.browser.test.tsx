import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/session.ts";
import type { Member, Server, ServerDetail } from "../servers/types.ts";
import { MemberActions } from "./MemberActions.tsx";

const member = (user_id: string, name: string): Member => ({
  user_id,
  name,
  username: name.toLowerCase(),
  avatar_url: null,
  nickname: null,
  server_avatar_url: null,
  joined_at: "2026-01-01T00:00:00Z",
  deactivated: false,
  bot: false,
  role: user_id === "lena" ? "owner" : "member",
  role_ids: [],
});
const SERVER: Pick<
  ServerDetail,
  "id" | "name" | "role" | "permissions" | "owner_id" | "members" | "roles"
> = {
  id: "s1",
  name: "Wohnzimmer",
  role: "owner",
  permissions: [],
  owner_id: "lena",
  roles: [],
  members: [member("lena", "Lena"), member("jonas", "Jonas")],
};

/** The server as Lena sees it once it is Jonas's (GEL-134). */
const HANDED_OVER: Server = {
  id: "s1",
  name: "Wohnzimmer",
  owner_id: "jonas",
  created_at: "2026-01-01T00:00:00Z",
  role: "member",
  permissions: [],
  member_permissions: [],
  default_notify_level: "all",
  system_channel_id: null,
  banner_url: null,
  description: "",
  role_choice: false,
  join_approval: false,
  join_request_prompt: null,
  join_message_required: false,
  needs_rules: false,
  rail_folder: null,
  stats_since: "2026-12-21T00:00:00Z",
  adult: false,
  adult_notice: false,
  accent: null,
  whiteboard: true,
  webhooks: true,
  afk_channel_id: null,
  afk_timeout_s: 900,
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
};

/** The JSON body of each kick or ban the page sent. */
let removals: { path: string; body: unknown }[] = [];
/** Each timeout given or lifted (GEL-113), and each nickname reset
 * (GEL-91). */
let timeouts: { method: string; path: string; body?: unknown }[] = [];
/** Whom the server was handed to (GEL-134). */
let transfers: unknown[] = [];

beforeEach(() => {
  removals = [];
  timeouts = [];
  transfers = [];
  useSession.setState({
    status: "authenticated",
    user: { id: "lena", name: "Lena", email: "lena@example.test" } as never,
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((url: string, init?: RequestInit) => {
      if (/\/(kick|ban)$/.test(url)) {
        removals.push({ path: url, body: JSON.parse(String(init?.body)) });
        return Promise.resolve(new Response(null, { status: 204 }));
      }
      if (url.endsWith("/transfer")) {
        transfers.push(JSON.parse(String(init?.body)));
        return Promise.resolve(
          new Response(JSON.stringify(HANDED_OVER), {
            headers: { "Content-Type": "application/json" },
          }),
        );
      }
      if (url.endsWith("/nickname")) {
        timeouts.push({ method: init?.method ?? "GET", path: url });
        return Promise.resolve(new Response(null, { status: 204 }));
      }
      if (url.endsWith("/timeout")) {
        const method = init?.method ?? "GET";
        if (method === "DELETE") {
          timeouts.push({ method, path: url });
          return Promise.resolve(new Response(null, { status: 204 }));
        }
        timeouts.push({
          method,
          path: url,
          body: JSON.parse(String(init?.body)),
        });
        return Promise.resolve(
          new Response(
            JSON.stringify({ timeout_until: "2999-01-01T00:00:00Z" }),
            { headers: { "Content-Type": "application/json" } },
          ),
        );
      }
      return Promise.resolve(
        new Response(JSON.stringify({ csrf_token: "csrf" }), {
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
});

afterEach(() => {
  useSession.setState({ status: "anonymous", user: null });
  vi.unstubAllGlobals();
});

async function open(
  action:
    "Vom Server entfernen" | "Sperren" | "Auszeit …" | "Besitz übertragen",
) {
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <MemberActions server={SERVER} member={SERVER.members[1]!} />
    </QueryClientProvider>,
  );
  await page.getByText("Moderation").click();
  await page.getByRole("button", { name: action }).click();
  return page.getByRole("alertdialog");
}

it("sends a ban with the reason typed, trimmed", async () => {
  const dialog = await open("Sperren");
  await expect.element(dialog.getByText("Jonas sperren?")).toBeVisible();
  const reason = dialog.getByRole("textbox", { name: "Grund (optional)" });
  await expect.element(reason).toHaveAttribute("maxlength", "500");
  await reason.fill("  Spam im Chat ");
  await expect.element(dialog.getByText("15 / 500 Zeichen")).toBeVisible();
  await dialog.getByRole("button", { name: "Sperren" }).click();

  await expect
    .poll(() => removals)
    .toEqual([
      {
        path: "/api/servers/s1/ban",
        body: {
          user_id: "jonas",
          reason: "Spam im Chat",
          delete_messages_seconds: 0,
        },
      },
    ]);
});

it("deletes the member's recent messages as far back as chosen (GEL-118)", async () => {
  const dialog = await open("Sperren");
  const choice = dialog.getByRole("radiogroup", {
    name: "Nachrichten löschen",
  });
  await expect
    .element(choice.getByRole("radio", { name: "Keine" }))
    .toBeChecked();
  for (const option of ["Letzte Stunde", "Letzte 7 Tage"])
    await expect
      .element(choice.getByRole("radio", { name: option }))
      .toBeVisible();
  await choice.getByRole("radio", { name: "Letzte 24 Stunden" }).click();
  await dialog.getByRole("button", { name: "Sperren" }).click();

  await expect
    .poll(() => removals)
    .toEqual([
      {
        path: "/api/servers/s1/ban",
        body: { user_id: "jonas", delete_messages_seconds: 86400 },
      },
    ]);
});

it("sends a kick without a reason when none was typed", async () => {
  const dialog = await open("Vom Server entfernen");
  // A kick deletes nothing: no choice, and no window in the request.
  await expect.element(dialog.getByRole("radiogroup")).not.toBeInTheDocument();
  await dialog.getByRole("textbox").fill("   ");
  await dialog.getByRole("button", { name: "Entfernen" }).click();

  await expect
    .poll(() => removals)
    .toEqual([{ path: "/api/servers/s1/kick", body: { user_id: "jonas" } }]);
});

it("sends nothing on Abbrechen", async () => {
  const dialog = await open("Sperren");
  await dialog.getByRole("textbox").fill("Spam");
  await dialog.getByRole("button", { name: "Abbrechen" }).click();

  await expect.element(dialog).not.toBeInTheDocument();
  expect(removals).toEqual([]);
});

it("says what is wrong with a reason the server would refuse", async () => {
  const dialog = await open("Sperren");
  await dialog.getByRole("textbox").fill("Spam\u0007");
  await dialog.getByRole("button", { name: "Sperren" }).click();

  await expect
    .element(dialog.getByText("Grund: ungültige Angabe."))
    .toBeVisible();
  expect(removals).toEqual([]);
});

// GEL-113: a timeout, the step before kick and ban.
it("gives a timeout of the length picked, with the reason typed", async () => {
  const dialog = await open("Auszeit …");
  await expect.element(dialog.getByText("Auszeit für Jonas")).toBeVisible();
  const lengths = dialog.getByRole("radiogroup", { name: "Dauer" });
  expect(
    lengths
      .getByRole("radio")
      .elements()
      .map((chip) => chip.textContent),
  ).toEqual([
    "60 Sekunden",
    "5 Minuten",
    "10 Minuten",
    "1 Stunde",
    "1 Tag",
    "1 Woche",
  ]);
  await lengths.getByRole("radio", { name: "1 Stunde" }).click();
  await dialog
    .getByRole("textbox", { name: "Grund (optional)" })
    .fill(" Streit ");
  await dialog.getByRole("button", { name: "Auszeit geben" }).click();

  await expect
    .poll(() => timeouts)
    .toEqual([
      {
        method: "PUT",
        path: "/api/servers/s1/members/jonas/timeout",
        body: { seconds: 3600, reason: "Streit" },
      },
    ]);
  await expect.element(dialog).not.toBeInTheDocument();
});

it("gives 10 minutes without a reason when nothing was changed", async () => {
  const dialog = await open("Auszeit …");
  await dialog.getByRole("button", { name: "Auszeit geben" }).click();

  await expect
    .poll(() => timeouts)
    .toEqual([
      {
        method: "PUT",
        path: "/api/servers/s1/members/jonas/timeout",
        body: { seconds: 600 },
      },
    ]);
});

it("lifts a running timeout at once", async () => {
  // A timeout as the server gives one, a week at most: an hour from now.
  // The view waits for its end with `setTimeout`, which holds about 24.8
  // days; a far end wraps around and, depending on the date, fires the
  // timer at once and renders again without end (GEL-637).
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <MemberActions
        server={SERVER}
        member={{
          ...SERVER.members[1]!,
          timeout_until: new Date(Date.now() + 3_600_000).toISOString(),
        }}
      />
    </QueryClientProvider>,
  );
  await page.getByText("Moderation").click();
  await page.getByRole("button", { name: "Auszeit aufheben" }).click();

  await expect
    .poll(() => timeouts)
    .toEqual([
      { method: "DELETE", path: "/api/servers/s1/members/jonas/timeout" },
    ]);
});

it("resets the member's nickname in the server at once (GEL-91)", async () => {
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <MemberActions
        server={SERVER}
        member={{ ...SERVER.members[1]!, nickname: "Jo" }}
      />
    </QueryClientProvider>,
  );
  await page.getByText("Moderation").click();
  await page.getByRole("button", { name: "Spitznamen zurücksetzen" }).click();

  await expect
    .poll(() => timeouts)
    .toEqual([
      { method: "DELETE", path: "/api/servers/s1/members/jonas/nickname" },
    ]);
});

it("transfers the ownership to the member once the server's name is typed (GEL-134)", async () => {
  await open("Besitz übertragen");
  const dialog = page.getByRole("dialog", { name: "Server übergeben" });
  // Whom it goes to is said, and is not up for choice.
  await expect.element(dialog.getByText("Jonas")).toBeVisible();
  await expect.element(dialog.getByText("@jonas")).toBeVisible();
  await expect.element(dialog.getByRole("combobox")).not.toBeInTheDocument();
  const submit = dialog.getByRole("button", { name: "Übergeben" });
  await expect.element(submit).toBeDisabled();

  await dialog
    .getByRole("textbox", { name: "Name des Servers zur Bestätigung" })
    .fill("Wohnzimmer");
  await submit.click();

  await expect.poll(() => transfers).toEqual([{ user_id: "jonas" }]);
  await expect.element(dialog).not.toBeInTheDocument();
});
