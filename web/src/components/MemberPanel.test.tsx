import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import type {
  Channel,
  Member,
  ServerDetail,
  ServerRole,
} from "../servers/types.ts";
import { InServer } from "../people/InServer.tsx";
import { MemberPanel } from "./MemberPanel.tsx";
import { setMemberPanelHidden } from "./memberPanelState.ts";

const SERVER = "server-1";
const at = "2026-11-17T00:00:00Z";

function member(n: number): Member {
  return {
    user_id: `user-${String(n).padStart(5, "0")}`,
    name: `Member ${String(n).padStart(5, "0")}`,
    username: `member.${n}`,
    avatar_url: null,
    nickname: null,
    server_avatar_url: null,
    joined_at: at,
    deactivated: false,
    bot: false,
    role: "member",
    role_ids: [],
    status_text: null,
    accent_color: null,
    avatar_decoration: null,
  } as Member;
}

function role(id: string, position: number, hoist: boolean): ServerRole {
  return {
    id,
    server_id: SERVER,
    name: id,
    color: "blue",
    color2: null,
    icon: null,
    permissions: [],
    position,
    hoist,
    mentionable: false,
    self_assignable: false,
    description: null,
    created_at: at,
  };
}

function server(members: Member[], roles: ServerRole[] = []): ServerDetail {
  return {
    default_notify_level: "all",
    id: SERVER,
    name: "Load",
    owner_id: members[0]?.user_id ?? "",
    created_at: at,
    role: "member",
    permissions: [],
    member_permissions: ["view_channels"],
    categories: [],
    channels: [],
    members,
    roles,
    emoji: [],
    welcome: null,
    directory_join_mode: null,
    channel_notices: [],
    forums: true,
    rules: null,
  } as unknown as ServerDetail;
}

function render(
  members: Member[],
  roles: ServerRole[] = [],
  channel?: Pick<Channel, "limited" | "role_ids" | "member_ids">,
): string {
  setMemberPanelHidden(false);
  const detail = server(members, roles);
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <InServer server={detail}>
        <MemberPanel server={detail} channel={channel} />
      </InServer>
    </QueryClientProvider>,
  );
}

const headings = (html: string) =>
  [...html.matchAll(/<h3[^>]*>([^<]*)<\/h3>/g)].map((match) => match[1]);

describe("member panel", () => {
  it("mounts only the rows in view, not every member (#613)", () => {
    const members = Array.from({ length: 2000 }, (_, n) => member(n));
    const html = render(members);
    const mounted = html.match(/role="listitem"/g)?.length ?? 0;
    expect(mounted).toBeGreaterThan(5);
    expect(mounted).toBeLessThan(60);
    // The whole list is still announced, as members: headings not counted.
    expect(html).toContain('aria-setsize="2000"');
    expect(html).toContain('aria-posinset="1"');
    expect(html).not.toContain('aria-setsize="2001"');
    expect(html).toContain("Member 00000");
    expect(html).not.toContain("Member 01999");
  });

  it("gives the list one Tab stop and the key hint on its first member", () => {
    // The list's edge (role="separator") is a Tab stop of its own.
    const html = render(
      Array.from({ length: 30 }, (_, n) => member(n)),
    ).replace(/<div role="separator"[^>]*><\/div>/, "");
    expect(html.match(/tabindex="0"/g)?.length).toBe(1);
    const first = /<button[^>]*tabindex="0"[^>]*>/.exec(html)?.[0] ?? "";
    expect(first).toContain('aria-label="Profil von Member 00000, Inhaber"');
    expect(first).toMatch(/aria-describedby="[^"]+"/);
    expect(html.match(/aria-describedby=/g)?.length).toBe(1);
  });

  it("heads a presence group with its count and fades offline rows", () => {
    // Nobody has presence yet: everyone is offline.
    const html = render([member(1), member(2), member(3)]);
    expect(headings(html)).toEqual(["Offline — 3"]);
    expect(html.match(/member-row is-offline/g)?.length).toBe(3);
  });

  it("labels a deactivated member's row, for the eye and the screen reader (GEL-287)", () => {
    const [kept, gone] = [1, 2].map(member);
    gone!.deactivated = true;
    const html = render([kept!, gone!]);
    const rows = html
      .split("<button")
      .filter((row) => row.includes("member-profile-button"));
    expect(rows[1]).toContain(
      'aria-label="Profil von Member 00002, Deaktiviert"',
    );
    expect(rows[1]).toContain("<small> · Deaktiviert</small>");
    expect(rows[0]).not.toContain("Deaktiviert");
  });

  it("draws offline names plain in their font and crowns the owner (GEL-321, GEL-82)", () => {
    const [owner, mod, plain] = [0, 1, 2].map(member);
    mod!.role_ids = ["Stammgäste", "Moderation"];
    mod!.name_font = "italic";
    mod!.name_color = "red";
    const html = render(
      [owner!, mod!, plain!],
      [
        { ...role("Moderation", 0, false), color: "violet" },
        role("Stammgäste", 1, false),
      ],
    );
    const names = [...html.matchAll(/<strong>(.*?)<\/strong>/g)].map(
      (match) => match[1] ?? "",
    );
    // Nobody has presence here: everyone is offline.
    expect(names[1]).not.toContain("--name-from");
    expect(names[1]).toContain("styled-name__text--italic");
    expect(names[1]).toContain("Member 00001");
    expect(names[2]).not.toContain("styled-name__text--");
    // Only the owner carries the crown, labelled "Inhaber".
    expect(names[0]).toContain('class="member-owner" title="Inhaber"');
    expect(html.match(/member-owner/g)?.length).toBe(1);
  });

  it("shows and sorts members by their nickname in the server (GEL-91)", () => {
    const [zora, plain, anton] = [1, 2, 3].map(member);
    zora!.nickname = "Zora";
    anton!.nickname = "Anton";
    const html = render([zora!, plain!, anton!]);
    const names = [...html.matchAll(/<strong>(.*?)<\/strong>/g)].map((match) =>
      match[1]!.replace(/<[^>]+>/g, ""),
    );
    expect(names).toEqual(["Anton", "Member 00002", "Zora"]);
    expect(html).toContain('aria-label="Profil von Zora, Inhaber"');
  });

  it("lists only who sees a limited channel, under who that is (GEL-99)", () => {
    const [owner, mod, single, other] = [0, 1, 2, 3].map(member);
    mod!.role_ids = ["Moderation"];
    const roles = [role("Moderation", 0, false)];
    const html = render([owner!, mod!, single!, other!], roles, {
      limited: true,
      role_ids: ["Moderation"],
      member_ids: [single!.user_id],
    });
    expect(html).toContain(
      '<p class="member-panel-access">Zugriff: Moderation, Member 00002</p>',
    );
    expect(html).toContain('aria-setsize="3"');
    expect(html).toContain("Member 00001");
    expect(html).toContain("Member 00002");
    expect(html).not.toContain("Member 00003");
  });

  it("keeps everyone and no access line in an open channel", () => {
    const html = render([member(0), member(1)], [], {
      limited: false,
      role_ids: [],
    });
    expect(html).not.toContain("member-panel-access");
    expect(html).toContain('aria-setsize="2"');
  });
});
