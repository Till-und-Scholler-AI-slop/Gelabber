// "Zugriff" in "Kanal bearbeiten" as it is used (GEL-99): ticking rows,
// adding a single member through the search, and the way to the roles.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { Channel, Member, ServerRole } from "../servers/types.ts";
import "../index.css";

const fixture = vi.hoisted(() => ({
  updates: [] as unknown[],
  navigations: [] as unknown[],
}));

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => (to: unknown) => {
    fixture.navigations.push(to);
    return Promise.resolve();
  },
}));
// What the dialog hands the cache and the API.
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useUpdateChannel: () => ({
    mutate: (update: unknown) => fixture.updates.push(update),
  }),
}));

import { ChannelDialog } from "./ServerDialogs.tsx";
import {
  fakeChannel,
  fakeMember,
  fakeRole,
  fakeServerDetail,
} from "../servers/fixtures.testing.ts";

const role = (id: string, name: string, position: number): ServerRole =>
  fakeRole(id, name, { position });
const person = (user_id: string, role_ids: string[] = []): Member =>
  fakeMember(user_id, user_id, {
    role: user_id === "lena" ? "owner" : "member",
    role_ids,
  });
const SERVER = fakeServerDetail({
  id: "s1",
  name: "Wohnzimmer",
  owner_id: "lena",
  role: "owner",
  permissions: ["manage_channels", "manage_server"],
  member_permissions: ["view_channels"],
  members: [
    person("lena"),
    person("jonas", ["r-mod"]),
    person("mira", ["r-reg"]),
    person("ada"),
  ],
  roles: [role("r-mod", "Moderation", 0), role("r-reg", "Stammgäste", 1)],
});
const channel = (role_ids: string[]): Channel =>
  fakeChannel("spiele", { limited: true, role_ids, member_ids: [] });

beforeEach(() => {
  fixture.updates.length = 0;
  fixture.navigations.length = 0;
});

function open(edited: Channel, onClose = () => {}, server = SERVER) {
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <ChannelDialog
        server={server}
        state={{ mode: "edit", channel: edited }}
        onClose={onClose}
      />
    </QueryClientProvider>,
  );
}

describe("Zugriff in Kanal bearbeiten (GEL-99)", () => {
  it("updates who sees the channel as a role is ticked", async () => {
    const screen = await open(channel([]));
    await expect.element(screen.getByText("Sehen den Kanal (1)")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Zugriff" }));
    await userEvent.click(screen.getByRole("checkbox", { name: "Moderation" }));
    await expect.element(screen.getByText("Sehen den Kanal (2)")).toBeVisible();
    await expect
      .element(screen.getByRole("listitem").filter({ hasText: "jonas" }))
      .toBeVisible();
  });

  it("says next to a role that every member can choose it (GEL-163)", async () => {
    const screen = await open(channel([]), undefined, {
      ...SERVER,
      roles: SERVER.roles.map((r) =>
        r.id === "r-reg" ? { ...r, self_assignable: true } : r,
      ),
    });
    await userEvent.click(screen.getByRole("button", { name: "Zugriff" }));
    await expect
      .element(
        screen.getByRole("checkbox", {
          name: "Stammgäste Jedes Mitglied kann diese Rolle selbst wählen.",
        }),
      )
      .toBeVisible();
    await expect
      .element(
        screen.getByRole("checkbox", { name: "Moderation", exact: true }),
      )
      .toBeVisible();
  });

  it("adds a single member through the search and sends member_ids", async () => {
    const screen = await open(channel(["r-mod"]));
    await userEvent.click(
      screen.getByRole("button", { name: "Mitglied hinzufügen" }),
    );
    await userEvent.fill(
      screen.getByRole("searchbox", { name: "Mitglieder suchen" }),
      "ad",
    );
    await userEvent.click(screen.getByRole("button", { name: "ada" }));
    await expect
      .element(screen.getByRole("button", { name: "ada entfernen" }))
      .toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Speichern" }));
    expect(fixture.updates).toEqual([
      {
        id: "spiele",
        patch: {
          name: "spiele",
          category_id: null,
          limited: true,
          role_ids: ["r-mod"],
          member_ids: ["ada"],
        },
      },
    ]);
  });

  it("leaves the search closed when room is made again after the last member", async () => {
    const many = Array.from({ length: 199 }, (_, n) => person(`gast${n}`));
    const screen = await open(
      { ...channel([]), member_ids: many.map((m) => m.user_id) },
      undefined,
      { ...SERVER, members: [...SERVER.members, ...many] },
    );
    const add = screen.getByRole("button", { name: "Mitglied hinzufügen" });
    await userEvent.click(add);
    await userEvent.click(screen.getByRole("button", { name: "ada" }));
    await expect.element(add).toBeDisabled();
    await userEvent.click(
      screen.getByRole("button", { name: "ada entfernen" }),
    );
    await expect.element(add).toBeEnabled();
    await expect.element(add).toHaveAttribute("aria-expanded", "false");
    await expect
      .element(screen.getByRole("searchbox", { name: "Mitglieder suchen" }))
      .not.toBeInTheDocument();
  });

  it("sends Nur Inhaber as limited with no roles and no members", async () => {
    const screen = await open(channel(["r-mod"]));
    await userEvent.click(screen.getByRole("button", { name: "Zugriff" }));
    await userEvent.click(
      screen.getByRole("checkbox", { name: "Nur Inhaber" }),
    );
    await userEvent.keyboard("{Escape}");
    await userEvent.click(screen.getByRole("button", { name: "Speichern" }));
    expect(fixture.updates).toEqual([
      {
        id: "spiele",
        patch: {
          name: "spiele",
          category_id: null,
          limited: true,
          role_ids: [],
          member_ids: [],
        },
      },
    ]);
  });

  it("goes to Server settings > Rollen from the hint", async () => {
    const onClose = vi.fn();
    const screen = await open(channel(["r-mod"]), onClose);
    await userEvent.click(screen.getByRole("button", { name: "Zugriff" }));
    await userEvent.click(
      screen.getByRole("link", {
        name: "Rollen legst du in den Servereinstellungen an.",
      }),
    );
    await vi.waitFor(() =>
      expect(fixture.navigations).toEqual([
        {
          to: "/s/$serverId/settings",
          params: { serverId: "s1" },
          hash: "server-settings-rollen",
        },
      ]),
    );
    expect(onClose).toHaveBeenCalled();
  });
});
