import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/session.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import { MemberActions } from "./MemberActions.tsx";

const member = (user_id: string, name: string): Member => ({
  user_id,
  name,
  avatar_url: null,
  joined_at: "2026-01-01T00:00:00Z",
  role: user_id === "lena" ? "owner" : "member",
  role_ids: [],
});
const SERVER: Pick<
  ServerDetail,
  "id" | "role" | "permissions" | "owner_id" | "members" | "roles"
> = {
  id: "s1",
  role: "owner",
  permissions: [],
  owner_id: "lena",
  roles: [],
  members: [member("lena", "Lena"), member("jonas", "Jonas")],
};

/** The JSON body of each kick or ban the page sent. */
let removals: { path: string; body: unknown }[] = [];

beforeEach(() => {
  removals = [];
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

async function open(action: "Vom Server entfernen" | "Sperren") {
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
  const reason = dialog.getByRole("textbox", { name: "Grund (freiwillig)" });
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
