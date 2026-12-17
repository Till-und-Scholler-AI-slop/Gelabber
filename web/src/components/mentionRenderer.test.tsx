import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { MessageContent } from "../messages/MessageContent.tsx";
import type { MentionRole } from "../messages/mentions.ts";
import { mentionRenderer, type MessagePing } from "./mentionRenderer.tsx";

const ADA = "0190f7a2-0000-7000-8000-00000000000a";
const BOB = "0190f7a2-0000-7000-8000-00000000000b";
const MEMBERS = [
  { id: ADA, name: "Ada" },
  { id: BOB, name: "Bob" },
];

const MOD = "0190f7a2-0000-7000-8000-0000000000a1";
const GONE = "0190f7a2-0000-7000-8000-0000000000af";
const moderation = (name = "Moderation"): MentionRole => ({
  id: MOD,
  name,
  color: "violet",
  mentionable: true,
  holders: [BOB],
});

function render(
  content: string,
  ping: Omit<MessagePing, "roles"> & { roles?: string[] },
  me = ADA,
  roles: MentionRole[] = [moderation()],
  interactive = true,
) {
  return renderToStaticMarkup(
    <MessageContent
      content={content}
      interactive={interactive}
      renderMention={mentionRenderer(MEMBERS, roles, me, content, {
        roles: [],
        ...ping,
      })}
    />,
  );
}

describe("mentions in markdown", () => {
  it("names tokens and marks the own kept mention", () => {
    const html = render(`**hi** <@${BOB}> <@${ADA}>`, {
      everyone: false,
      mentions: [ADA, BOB],
    });
    expect(html).toContain("<strong>hi</strong>");
    expect(html).toContain('<span class="lr-mention ">@Bob</span>');
    expect(html).toContain('<span class="lr-mention is-me">@Ada</span>');
  });

  it("leaves unpinged keywords as text, code untouched", () => {
    const none = { everyone: false, mentions: [] };
    const html = render(`@everyone \`<@${BOB}>\``, none);
    expect(html).not.toContain("lr-mention");
    expect(html).toContain("@everyone");
    expect(html).toContain(`&lt;@${BOB}&gt;`);
  });

  it("highlights @here for whom it reached", () => {
    const reached = { everyone: false, mentions: [BOB] };
    expect(render("@here", reached, BOB)).toContain("is-me");
    expect(render("@here", reached, ADA)).toContain(
      'title="Alle, die gerade online waren"',
    );
  });

  it("does not count the author a reply mentioned as reached by @here (GEL-228)", () => {
    // @here went out as text; the reply mentioned Bob, whom it answers.
    const reply = { everyone: false, mentions: [BOB], replied: BOB };
    expect(render("@here", reply, BOB)).toBe("<span><span>@here</span></span>");
  });
});

describe("role mentions in markdown (GEL-107)", () => {
  const reached = { everyone: false, mentions: [BOB], roles: [MOD] };

  it("draws a role mentioned with effect as a chip in its colour", () => {
    const html = render(`hi <@&${MOD}>`, reached);
    expect(html).toContain(
      '<button type="button" class="lr-mention lr-mention--role" style="--role-color:var(--lr-role-violet)" aria-haspopup="dialog" aria-expanded="false">',
    );
    expect(html).toContain(
      '<span class="role-name" style="--role-name:var(--lr-role-violet-name);--role-dot:var(--lr-role-violet-dot);--role-color:var(--lr-role-violet)">@Moderation<span class="role-name__dot" aria-hidden="true"></span></span>',
    );
    // A search hit is itself a button: the chip is no button there.
    expect(render(`<@&${MOD}>`, reached, ADA, [moderation()], false)).toMatch(
      /^<span><span><span class="lr-mention lr-mention--role" style="[^"]+"><span class="role-name"[^>]*>@Moderation/,
    );
  });

  it("draws a role without colour as a neutral chip (GEL-323)", () => {
    const html = render(`<@&${MOD}>`, reached, ADA, [
      { ...moderation(), color: "none" },
    ]);
    expect(html).toContain(
      '<button type="button" class="lr-mention lr-mention--role" aria-haspopup="dialog" aria-expanded="false"><span>@Moderation</span></button>',
    );
    expect(html).not.toContain("--lr-role-none");
  });

  it("names a role the message did not reach as plain text, and an unknown one", () => {
    const none = { everyone: false, mentions: [] };
    expect(render(`<@&${MOD}>`, none)).toBe(
      "<span><span>@Moderation</span></span>",
    );
    expect(render(`<@&${GONE}>`, reached)).toBe(
      "<span><span>@unbekannte Rolle</span></span>",
    );
  });

  it("shows the role's current name after a rename", () => {
    const html = render(`<@&${MOD}>`, reached, ADA, [moderation("Mods")]);
    expect(html).toContain(">@Mods<");
    expect(html).not.toContain("Moderation");
  });

  it("marks the chip as one's own for a holder the message mentions", () => {
    expect(render(`<@&${MOD}>`, reached, BOB)).toContain(
      'class="lr-mention lr-mention--role is-me"',
    );
    // Not for one who does not hold the role.
    expect(render(`<@&${MOD}>`, reached, ADA)).not.toContain("is-me");
  });

  it("does not count those a role reached as reached by @here", () => {
    // @here went out as text; the role reached Bob.
    expect(render(`@here <@&${MOD}>`, reached, BOB)).toMatch(
      /^<span><span>@here<\/span>/,
    );
  });
});
