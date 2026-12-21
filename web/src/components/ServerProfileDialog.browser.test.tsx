// "Serverprofil bearbeiten" (GEL-91): what the dialog sends, and what it
// says when the server refuses.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/session.ts";
import type { Member } from "../servers/types.ts";
import { ServerProfileDialog } from "./ServerProfileDialog.tsx";

const lena: Member = {
  user_id: "lena",
  name: "Lena",
  username: "lena",
  avatar_url: null,
  joined_at: "2026-01-01T00:00:00Z",
  deactivated: false,
  role: "member",
  role_ids: [],
  nickname: "Leni",
};

/** Each PATCH the dialog sent, by its body. */
let sent: unknown[] = [];
/** What the server answers the next PATCH. */
let answer: () => Response;

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });

beforeEach(() => {
  sent = [];
  answer = () => json({ nickname: "saved" });
  useSession.setState({
    status: "authenticated",
    user: { id: "lena", name: "Lena", email: "lena@example.test" } as never,
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((url: string, init?: RequestInit) => {
      if (url.endsWith("/servers/s1/members/me") && init?.method === "PATCH") {
        sent.push(JSON.parse(String(init.body)));
        return Promise.resolve(answer());
      }
      return Promise.resolve(json({ csrf_token: "csrf" }));
    }),
  );
});

afterEach(() => {
  useSession.setState({ status: "anonymous", user: null });
  vi.unstubAllGlobals();
});

async function open(onClose = () => {}) {
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <ServerProfileDialog
        server={{ id: "s1", members: [lena] }}
        open
        onClose={onClose}
      />
    </QueryClientProvider>,
  );
  const dialog = page.getByRole("dialog", { name: "Serverprofil bearbeiten" });
  return { dialog, field: dialog.getByRole("textbox", { name: "Spitzname" }) };
}

it("starts with the nickname saved, the account's name as the placeholder", async () => {
  const { field } = await open();
  await expect.element(field).toHaveValue("Leni");
  await expect.element(field).toHaveAttribute("placeholder", "Lena");
  await expect.element(field).toHaveAttribute("maxlength", "64");
});

it("sends the nickname trimmed and closes", async () => {
  const onClose = vi.fn();
  const { dialog, field } = await open(onClose);
  await field.fill("  Lenchen  ");
  await dialog.getByRole("button", { name: "Speichern" }).click();

  await expect.poll(() => sent).toEqual([{ nickname: "Lenchen" }]);
  await expect.poll(() => onClose.mock.calls.length).toBe(1);
});

it("clears the nickname with an empty field", async () => {
  const { dialog, field } = await open();
  await field.fill("   ");
  await dialog.getByRole("button", { name: "Speichern" }).click();

  await expect.poll(() => sent).toEqual([{ nickname: null }]);
});

it("says at the field why the server refused the nickname, and stays open", async () => {
  answer = () =>
    json({ error: "validation_failed", fields: { nickname: "reserved" } }, 422);
  const onClose = vi.fn();
  const { dialog, field } = await open(onClose);
  await field.fill("Lena (Operator)");
  await dialog.getByRole("button", { name: "Speichern" }).click();

  await expect
    .element(
      dialog.getByText(
        "Namen, die auf „(Operator)“ enden, sind den Betreibern vorbehalten.",
        { exact: true },
      ),
    )
    .toBeVisible();
  await expect.element(field).toHaveAttribute("aria-invalid", "true");
  expect(onClose).not.toHaveBeenCalled();
});

it("says so when a timeout keeps the user from saving", async () => {
  answer = () => json({ error: "timed_out" }, 403);
  const { dialog, field } = await open();
  await field.fill("Lenchen");
  await dialog.getByRole("button", { name: "Speichern" }).click();

  await expect
    .element(dialog.getByRole("alert"))
    .toHaveTextContent("Du hast auf diesem Server eine Auszeit.");
});

it("turns down control characters before sending", async () => {
  const { dialog, field } = await open();
  await field.fill("Le\u0007na");
  await userEvent.click(dialog.getByRole("button", { name: "Speichern" }));

  await expect
    .element(dialog.getByText("Der Spitzname enthält Steuerzeichen."))
    .toBeVisible();
  expect(sent).toEqual([]);
});
