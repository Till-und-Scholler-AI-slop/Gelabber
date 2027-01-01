import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ api: vi.fn(), copy: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: sent.api,
}));
vi.mock("../servers/clipboard.ts", () => ({ copyText: sent.copy }));

import { ApiError } from "../api/client.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { Toasts } from "../components/Toasts.tsx";
import { formatDate } from "../i18n/format.ts";
import type { Bot, Member, ServerDetail } from "../servers/types.ts";
import { BotList } from "./ServerBots.tsx";
import { signIn } from "../auth/session.testing.ts";

const TOKEN = "gB7kq0Yp3vR9sT1uW5xZ2aC4dE6fG8hJ0kL2mN4pQ6r";

const bot = (user_id: string, name: string): Bot => ({
  user_id,
  name,
  avatar_url: null,
  created_by: { id: "u1", name: "Ada" },
  created_at: "2026-12-19T10:00:00Z",
  last_used_at: null,
});

const member = (user_id: string, name: string, extra: Partial<Member> = {}) =>
  ({
    user_id,
    name,
    username: user_id,
    avatar_url: null,
    role: "member",
    role_ids: [],
    joined_at: "2026-01-01T00:00:00Z",
    deactivated: false,
    bot: false,
    ...extra,
  }) as Member;

const role = (id: string, position: number) =>
  ({
    id,
    name: id,
    color: "blue",
    permissions: [],
    position,
  }) as unknown as ServerDetail["roles"][number];

const server = (members: Member[]) =>
  ({
    id: "s1",
    name: "Filmclub",
    owner_id: "lena",
    role: "member",
    permissions: ["manage_server"],
    member_permissions: [],
    members,
    roles: [role("Leitung", 0), role("Team", 1)],
  }) as unknown as ServerDetail;

/** The server's answers, over the bots it holds. */
let bots: Bot[];
beforeEach(() => {
  bots = [];
  sent.copy.mockReset().mockResolvedValue(true);
  sent.api.mockReset().mockImplementation(async (path, options = {}) => {
    const { method = "GET", body } = options;
    if (path === "/servers/s1/bots" && method === "GET") return [...bots];
    if (path === "/servers/s1/bots" && method === "POST") {
      const made = bot("b1", body.name);
      bots = [...bots, made];
      return { ...made, token: TOKEN };
    }
    if (method === "PATCH") {
      bots = bots.map((one) => ({ ...one, name: body.name }));
      return bots[0];
    }
    if (path.endsWith("/token")) return { token: TOKEN };
    if (method === "DELETE") bots = [];
    return null;
  });
  signIn("u1", "Ada");
});

const ada = member("u1", "Ada", { role_ids: ["Team"] });

const show = (members: Member[] = [ada]) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <BotList server={server(members)} onManageRoles={() => {}} />
      <ConfirmHost />
      <Toasts />
    </QueryClientProvider>,
  );

const button = (name: string) =>
  page.getByRole("button", { name, exact: true });

/** Picks `item` in the menu of the row of `name`. */
const fromMenu = async (name: string, item: string) => {
  await button(`Weitere Aktionen für ${name}`).click();
  await page.getByRole("menuitem", { name: item }).click();
};

describe("the bots of a server (GEL-292)", () => {
  it("creates a bot and shows its token this once", async () => {
    await show();
    await expect.element(page.getByText("Noch keine Bots.")).toBeVisible();
    await button("Bot erstellen").click();
    const dialog = page.getByRole("dialog", { name: "Bot erstellen" });
    await dialog.getByRole("textbox", { name: "Name" }).fill(" Wetter ");
    await dialog.getByRole("button", { name: "Bot erstellen" }).click();

    const token = page.getByRole("dialog", { name: "Token von Wetter" });
    await expect
      .element(token.getByRole("textbox", { name: "Token" }))
      .toHaveValue(TOKEN);
    await token.getByRole("button", { name: "Token kopieren" }).click();
    expect(sent.copy).toHaveBeenCalledWith(TOKEN);
    await token.getByRole("button", { name: "Fertig" }).click();
    await expect.element(token).not.toBeInTheDocument();

    await expect
      .element(page.getByText("Token noch nicht benutzt"))
      .toBeVisible();
    expect(document.body.innerHTML).not.toContain(TOKEN);
  });

  it("shows the token also when the dialog is closed before the answer", async () => {
    const answer = sent.api.getMockImplementation()!;
    let release = () => {};
    const held = new Promise<void>((resolve) => (release = resolve));
    sent.api.mockImplementation(async (path, options) => {
      if (options?.method === "POST") await held;
      return answer(path, options);
    });
    await show();
    await button("Bot erstellen").click();
    const dialog = page.getByRole("dialog", { name: "Bot erstellen" });
    await dialog.getByRole("textbox", { name: "Name" }).fill("Wetter");
    await dialog.getByRole("button", { name: "Bot erstellen" }).click();
    await userEvent.keyboard("{Escape}");
    await expect.element(dialog).not.toBeInTheDocument();
    release();
    await expect
      .element(page.getByRole("textbox", { name: "Token" }))
      .toHaveValue(TOKEN);
  });

  it("renames a bot, gives it a new token and deletes it", async () => {
    bots = [bot("b1", "Wetter")];
    await show([ada, member("b1", "Wetter", { bot: true })]);
    await fromMenu("Wetter", "Bot bearbeiten");
    await page.getByRole("textbox", { name: "Name" }).fill("Frosch");
    await button("Speichern").click();
    await expect.element(button("Weitere Aktionen für Frosch")).toBeVisible();

    await fromMenu("Frosch", "Neues Token");
    await button("Neues Token").click();
    const token = page.getByRole("dialog", { name: "Token von Frosch" });
    await token.getByRole("button", { name: "Token kopieren" }).click();
    await token.getByRole("button", { name: "Fertig" }).click();

    await fromMenu("Frosch", "Löschen");
    await button("Löschen").click();
    await expect.element(page.getByText("Noch keine Bots.")).toBeVisible();
  });

  it("says when a bot's token was last used", async () => {
    const last_used_at = "2026-12-20T09:30:00Z";
    bots = [{ ...bot("b1", "Wetter"), last_used_at }];
    await show([ada, member("b1", "Wetter", { bot: true })]);
    await expect
      .element(
        page.getByText(
          `Token zuletzt benutzt: ${formatDate(last_used_at, { dateStyle: "medium", timeStyle: "short" })}`,
          { exact: false },
        ),
      )
      .toBeVisible();
  });

  it("offers no changes to a bot ranked above the reader, and no eleventh", async () => {
    bots = Array.from({ length: 10 }, (_, n) => bot(`b${n}`, `Bot ${n}`));
    await show([
      ada,
      ...bots.map(({ user_id, name }, n) =>
        member(user_id, name, {
          bot: true,
          role_ids: n === 0 ? ["Leitung"] : [],
        }),
      ),
    ]);
    await expect.element(button("Weitere Aktionen für Bot 1")).toBeVisible();
    await expect
      .element(button("Weitere Aktionen für Bot 0"))
      .not.toBeInTheDocument();
    await expect.element(button("Bot erstellen")).toBeDisabled();
    await expect.element(page.getByText("Höchstens 10 Bots.")).toBeVisible();
  });

  it("says why a token is refused", async () => {
    bots = [bot("b1", "Wetter")];
    await show([ada, member("b1", "Wetter", { bot: true })]);
    await expect.element(button("Weitere Aktionen für Wetter")).toBeVisible();
    sent.api.mockRejectedValue(new ApiError("permission_not_held", 403, ""));
    await fromMenu("Wetter", "Neues Token");
    await button("Neues Token").click();
    await expect
      .element(page.getByText("Dieser Bot hat mehr Rechte als du."))
      .toBeVisible();
  });
});
