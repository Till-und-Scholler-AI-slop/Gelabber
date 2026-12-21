// "Serverprofil bearbeiten" (GEL-91, GEL-94): what the dialog sends, what it
// shows of the account, and what it says when the server refuses.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/session.ts";
import type { ServerProfile } from "../servers/types.ts";
import { ServerProfileDialog } from "./ServerProfileDialog.tsx";

const ID = "0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
const PICTURE = `/api/server-avatars/${ID}/${ID}/${ID}`;

/** What the server holds. */
let profile: ServerProfile;
/** Each write the dialog sent: method, path under the member, and body. */
let sent: [string, string, unknown][] = [];
/** A refusal of the next write. */
let refusal: (() => Response) | null;

beforeEach(() => {
  sent = [];
  refusal = null;
  profile = {
    nickname: "Leni",
    avatar_url: null,
    banner_url: null,
    bio: null,
    pronouns: "sie/ihr",
  };
  useSession.setState({
    status: "authenticated",
    user: {
      id: "lena",
      name: "Lena",
      email: "lena@example.test",
      bio: "Mag Filme",
      avatar_url: null,
    } as never,
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((url: string, init?: RequestInit) => {
      if (url.endsWith("/users/lena?server=s1"))
        return Promise.resolve(
          Response.json({ id: "lena", server_profile: profile }),
        );
      const part = /\/servers\/s1\/members\/me(.*)$/.exec(url)?.[1];
      if (part !== undefined && init?.method) {
        const body =
          typeof init.body === "string" ? JSON.parse(init.body) : init.body;
        sent.push([init.method, part, body ?? null]);
        if (refusal) return Promise.resolve(refusal());
        profile =
          part === ""
            ? { ...profile, ...body }
            : {
                ...profile,
                [`${part.slice(1)}_url`]:
                  init.method === "PUT" ? PICTURE : null,
              };
        return Promise.resolve(Response.json(profile));
      }
      return Promise.resolve(Response.json({ csrf_token: "csrf" }));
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
      <ServerProfileDialog server={{ id: "s1" }} open onClose={onClose} />
    </QueryClientProvider>,
  );
  const dialog = page.getByRole("dialog", { name: "Serverprofil bearbeiten" });
  const field = dialog.getByRole("textbox", { name: "Spitzname" });
  await expect.element(field).toBeVisible();
  return {
    dialog,
    field,
    save: () => dialog.getByRole("button", { name: "Speichern" }).click(),
    account: (name: string) =>
      dialog.getByRole("button", { name: `${name}: Kontowert verwenden` }),
  };
}

/** A 600×400 PNG in a file. */
async function picture() {
  const canvas = new OffscreenCanvas(600, 400);
  canvas.getContext("2d")!.fillRect(0, 0, 600, 400);
  return new File([await canvas.convertToBlob()], "bild.png", {
    type: "image/png",
  });
}

it("starts with what is saved, the account's values as placeholders", async () => {
  const { dialog, field } = await open();
  await expect.element(field).toHaveValue("Leni");
  await expect.element(field).toHaveAttribute("placeholder", "Lena");
  await expect.element(field).toHaveAttribute("maxlength", "64");
  const about = dialog.getByRole("textbox", { name: "Über mich" });
  await expect.element(about).toHaveValue("");
  await expect.element(about).toHaveAttribute("placeholder", "Mag Filme");
  await expect
    .element(dialog.getByRole("textbox", { name: "Pronomen" }))
    .toHaveValue("sie/ihr");
});

// The row's style once came with the settings page alone.
it("keeps the emoji button on the row of the about text's count", async () => {
  const { dialog } = await open();
  const count = dialog.getByText("0 / 300 Zeichen").element();
  const emoji = dialog.getByRole("button", { name: "Emoji einfügen" });
  const [row, button] = [count, emoji.element()].map((one) =>
    one.getBoundingClientRect(),
  );
  expect(button!.left).toBeGreaterThan(row!.right);
  expect(button!.top).toBeLessThan(row!.bottom);
});

it("sends the texts that changed, trimmed, and closes", async () => {
  const onClose = vi.fn();
  const { dialog, field, save } = await open(onClose);
  await field.fill("  Lenchen  ");
  await dialog
    .getByRole("textbox", { name: "Über mich" })
    .fill("Heilt im **Raid**");
  await save();

  await expect
    .poll(() => sent)
    .toEqual([
      ["PATCH", "", { nickname: "Lenchen", bio: "Heilt im **Raid**" }],
    ]);
  await expect.poll(() => onClose.mock.calls.length).toBe(1);
});

it("goes back to the account's values", async () => {
  const { account, save } = await open();
  await expect.element(account("Über mich")).toBeDisabled();
  await account("Spitzname").click();
  await account("Pronomen").click();
  await save();

  await expect
    .poll(() => sent)
    .toEqual([["PATCH", "", { nickname: null, pronouns: null }]]);
});

it("uploads a cropped picture at once, and goes back to the account's", async () => {
  const { dialog, account } = await open();
  await expect.element(account("Profilbild")).toBeDisabled();
  await userEvent.upload(
    dialog.getByLabelText("Avatar-Bild auswählen"),
    await picture(),
  );
  await page
    .getByRole("dialog", { name: "Bild zuschneiden" })
    .getByRole("button", { name: "Anwenden" })
    .click();

  await expect.poll(() => sent.length).toBe(1);
  const [method, path, body] = sent[0]!;
  expect([method, path]).toEqual(["PUT", "/avatar"]);
  const image = await createImageBitmap(body as Blob);
  expect([image.width, image.height]).toEqual([256, 256]);
  await expect.element(dialog.getByText("Gespeichert.")).toBeVisible();

  await account("Profilbild").click();
  await expect.poll(() => sent[1]).toEqual(["DELETE", "/avatar", null]);
  await expect.element(account("Profilbild")).toBeDisabled();
});

it("says at the field why the server refused the nickname, and stays open", async () => {
  refusal = () =>
    Response.json(
      { error: "validation_failed", fields: { nickname: "reserved" } },
      { status: 422 },
    );
  const onClose = vi.fn();
  const { dialog, field, save } = await open(onClose);
  await field.fill("Lena (Operator)");
  await save();

  await expect
    .element(
      dialog.getByText(
        "Namen, die auf „(Operator)“ enden, sind den Betreibern vorbehalten.",
        { exact: true },
      ),
    )
    .toBeVisible();
  await expect.element(field).toHaveAttribute("aria-invalid", "true");
  await expect.element(field).toHaveFocus();
  expect(onClose).not.toHaveBeenCalled();
});

it("says so when a timeout keeps the user from saving", async () => {
  refusal = () => Response.json({ error: "timed_out" }, { status: 403 });
  const { dialog, field, save } = await open();
  await field.fill("Lenchen");
  await save();

  await expect
    .element(dialog.getByRole("alert"))
    .toHaveTextContent("Du hast auf diesem Server eine Auszeit.");
});

it("turns down control characters and a text too long before sending", async () => {
  const { dialog, field, save } = await open();
  await field.fill("Le\u0007na");
  await dialog
    .getByRole("textbox", { name: "Über mich" })
    .fill("a".repeat(301));
  await save();

  await expect
    .element(dialog.getByText("Der Spitzname enthält Steuerzeichen."))
    .toBeVisible();
  await expect
    .element(dialog.getByRole("textbox", { name: "Über mich" }))
    .toHaveAttribute("aria-invalid", "true");
  expect(sent).toEqual([]);
});
