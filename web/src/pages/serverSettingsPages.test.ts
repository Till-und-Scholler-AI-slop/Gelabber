import { describe, expect, it } from "vitest";

import { fakeMember } from "../servers/fixtures.testing.ts";
import type { Permission } from "../servers/types.ts";
import {
  firstPage,
  pageOfHash,
  serverSettingsPages,
  transferCandidates,
} from "./serverSettingsPages.ts";

const pages = (
  permissions: Permission[],
  owner = false,
  directory: boolean | undefined = undefined,
) =>
  serverSettingsPages(
    { role: owner ? "owner" : "member", permissions },
    directory,
  );

describe("who sees which page of the server settings", () => {
  it("follows manage_server and moderate_members", () => {
    expect(pages(["send_messages"])).toEqual(["mitglieder"]);
    // The ban list needs moderate_members, as unbanning does; the audit log
    // either (GEL-140).
    expect(pages(["moderate_members"])).toEqual([
      "offen",
      "mitglieder",
      "sperren",
      "protokoll",
    ]);
    expect(pages(["manage_server"])).toEqual([
      "auftritt",
      "regeln",
      "emojis",
      "mitglieder",
      "rollen",
      "einladungen",
      "schutz",
      "protokoll",
      "bots",
      "statistik",
    ]);
  });

  // GEL-136: flags go to whoever may act on a message or its author.
  it("shows Offen to flag moderators, and Weitergeben to the owner alone", () => {
    expect(pages(["manage_messages"])).toContain("offen");
    expect(pages(["manage_server", "send_messages"])).not.toContain("offen");
    expect(pages([], true)).toEqual(
      expect.arrayContaining(["offen", "weitergeben"]),
    );
    expect(pages(["manage_server", "moderate_members"])).not.toContain(
      "weitergeben",
    );
  });

  it("shows the directory to the owner once the instance answered, also switched off (GEL-219)", () => {
    expect(pages([], true, true)).toContain("verzeichnis");
    expect(pages([], true, false)).toContain("verzeichnis");
    expect(pages([], true)).not.toContain("verzeichnis");
    expect(pages(["moderate_members"], false, true)).not.toContain(
      "verzeichnis",
    );
  });
});

it("starts at Offen only while something waits there", () => {
  expect(firstPage(["offen", "auftritt"], 2)).toBe("offen");
  expect(firstPage(["offen", "auftritt"], 0)).toBe("auftritt");
  expect(firstPage(["mitglieder"], 0)).toBe("mitglieder");
});

// Notifications and links in messages keep the sections of the old page.
it("knows the old sections by their page", () => {
  expect(pageOfHash("server-settings-beitrittsanfragen")).toBe("offen");
  expect(pageOfHash("server-settings-sicherheit")).toBe("schutz");
  expect(pageOfHash("server-settings-rollen")).toBe("rollen");
  expect(pageOfHash("server-settings-constructor")).toBeNull();
  expect(pageOfHash("rollen")).toBeNull();
});

it("hands a server to every member but the owner and deactivated accounts", () => {
  const lena = fakeMember("lena", "Lena", { role: "owner" });
  const ada = fakeMember("ada", "Ada", {});
  const left = fakeMember("left", "Tom", { deactivated: true });
  expect(
    transferCandidates({ owner_id: "lena", members: [lena, ada, left] }),
  ).toEqual([ada]);
  expect(transferCandidates({ owner_id: "lena", members: [lena] })).toEqual([]);
});
