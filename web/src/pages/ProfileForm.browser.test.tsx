import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import type { ProfilePatch, User } from "../auth/types.ts";

/** The signed-in user as the session store holds it; writes replace it. */
const session = vi.hoisted(() => ({
  user: undefined as User | undefined,
  render: undefined as ((user: User) => void) | undefined,
  patches: [] as ProfilePatch[],
  /** What the next write fails with, if anything. */
  refusal: undefined as Error | undefined,
}));
vi.mock("../auth/session.ts", () => ({
  claimProfileWrite: () => () => {},
  useProfileWrites: (select: (state: { pending: number }) => unknown) =>
    select({ pending: 0 }),
  updateProfile: async (patch: ProfilePatch) => {
    session.patches.push(patch);
    if (session.refusal) throw session.refusal;
    const updated = { ...session.user!, ...patch } as User;
    if (patch.avatar_url === "") updated.avatar_url = null;
    session.user = updated;
    session.render?.(updated);
    return updated;
  },
  uploadAvatar: vi.fn(),
  uploadBanner: vi.fn(),
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useBlocker: () => undefined,
}));

import { ProfileForm } from "./ProfileForm.tsx";

const ADA: User = {
  id: "0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60",
  email: "ada@example.com",
  name: "Ada",
  username: "ada",
  username_chosen: true,
  avatar_url: null,
  created_at: "2026-01-01T00:00:00Z",
  locale: "de",
};

function Harness() {
  const [user, setUser] = useState(session.user!);
  useEffect(() => {
    session.render = setUser;
  }, []);
  return <ProfileForm user={user} />;
}

async function renderForm(user: User) {
  session.user = user;
  session.patches = [];
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <Harness />
    </QueryClientProvider>,
  );
  return {
    preview: page.getByRole("group", { name: "Vorschau deiner Profilkarte" }),
    form: page.getByRole("form", { name: "Profil bearbeiten" }),
  };
}

beforeEach(() => {
  session.render = undefined;
  session.refusal = undefined;
});

describe("profile settings", () => {
  it("edits name and card on one page, and the preview follows the typing", async () => {
    const { preview, form } = await renderForm(ADA);
    await expect
      .element(form.getByRole("textbox", { name: "Name" }))
      .toHaveValue("Ada");
    await expect
      .element(form.getByRole("textbox", { name: "Pronomen" }))
      .toBeVisible();

    await userEvent.fill(form.getByRole("textbox", { name: "Name" }), "Grace");
    await expect
      .element(preview.getByRole("heading", { name: "Grace" }))
      .toBeVisible();
    // Text waits for the save bar; one Speichern saves name and card.
    expect(session.patches).toEqual([]);
    await userEvent.fill(
      form.getByRole("textbox", { name: "Pronomen" }),
      "sie/ihr",
    );
    await userEvent.click(form.getByRole("button", { name: "Speichern" }));
    await expect.element(form.getByText("Gespeichert.")).toBeVisible();
    expect(session.patches).toEqual([{ name: "Grace", pronouns: "sie/ihr" }]);
  });

  it("removes a linked picture at once, like an uploaded one", async () => {
    const { form } = await renderForm({
      ...ADA,
      avatar_url: "https://cdn.example/ada.png",
    });
    await userEvent.click(form.getByRole("button", { name: "Entfernen" }));
    await expect
      .element(form.getByText("Profilbild gespeichert."))
      .toBeVisible();
    expect(session.patches).toEqual([{ avatar_url: "" }]);
    await expect
      .element(form.getByRole("textbox", { name: "Avatar-URL" }))
      .toHaveValue("");
    // Nothing is left to save.
    await expect
      .element(form.getByText("Ungespeicherte Änderungen"))
      .not.toBeInTheDocument();
  });

  // GEL-269
  it("saves a changed username, and says at the field when it was one too many", async () => {
    const { preview, form } = await renderForm(ADA);
    const username = form.getByRole("textbox", { name: "Benutzername" });
    await userEvent.fill(username, "@Ada.L");
    await expect.element(preview.getByText("@ada.l")).toBeVisible();
    await userEvent.click(form.getByRole("button", { name: "Speichern" }));
    await expect.element(form.getByText("Gespeichert.")).toBeVisible();
    await expect.element(username).toHaveValue("ada.l");

    session.refusal = new ApiError(
      "username_change_limit",
      409,
      "",
      {},
      3 * 86_400,
    );
    await userEvent.fill(username, "ada.m");
    await userEvent.click(form.getByRole("button", { name: "Speichern" }));
    await expect
      .element(username)
      .toHaveAccessibleDescription(
        "Du hast deinen Benutzernamen schon zweimal in 7 Tagen geändert. Wieder möglich in 3 Tagen.",
      );
    expect(session.patches).toEqual([
      { username: "ada.l" },
      { username: "ada.m" },
    ]);
  });

  // GEL-191: only the operators' conversation is called "… (Operator)".
  it("says why a name ending in (Operator) is refused", async () => {
    session.refusal = new ApiError("validation_failed", 422, "", {
      name: "reserved",
    });
    const { form } = await renderForm(ADA);
    const name = form.getByRole("textbox", { name: "Name" });
    await userEvent.fill(name, "Gelabber (Operator)");
    await userEvent.click(form.getByRole("button", { name: "Speichern" }));
    await expect
      .element(name)
      .toHaveAccessibleDescription(
        /Namen, die auf „\(Operator\)“ enden, sind den Betreibern vorbehalten\./,
      );
  });
});
