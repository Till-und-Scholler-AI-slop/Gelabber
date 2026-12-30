import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import type { ProfileBadge } from "../profile/badges.ts";

import { AvatarFrame } from "./AvatarFrame.tsx";
import { ProfileCardView } from "./ProfileCard.tsx";

const BANNER =
  "/api/banners/0f8fad5b-d9cb-469f-a165-70867728950e/0f8fad5b-d9cb-469f-a165-70867728950e";

describe("profile card", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("shows every part someone filled in", () => {
    const html = renderToStaticMarkup(
      <ProfileCardView
        id="u1"
        person={{
          name: "Ada",
          username: "ada",
          avatar_url: null,
          pronouns: "sie/ihr",
          status_text: "Rechnet gerade",
          bio: "Mathematikerin.\nSchreibt Programme.",
          accent_color: "#00aa88",
          banner_url: BANNER,
          avatar_decoration: "stars",
        }}
        presence="o"
      />,
    );
    expect(html).toMatch(
      /<h3><span class="styled-name"><span class="styled-name__text">Ada<\/span><\/span><\/h3><div[^>]*><span>@ada<\/span>/,
    );
    expect(html).toContain("sie/ihr");
    expect(html).toContain("Rechnet gerade");
    expect(html).toContain("Über mich");
    expect(html).toContain("Mathematikerin.\nSchreibt Programme.");
    expect(html).toContain(`src="${BANNER}"`);
    expect(html).toContain("--profile-accent:#00aa88");
    expect(html).toContain("gel-deco gel-deco-stars");
    expect(html).toContain("Online");
  });

  it("says a deactivated account is deactivated, in place of its presence (GEL-287)", () => {
    const card = (deactivated: boolean) =>
      renderToStaticMarkup(
        <ProfileCardView
          id="u1"
          person={{ name: "Ada", avatar_url: null, deactivated }}
          presence="x"
        />,
      );
    expect(card(true)).toContain(
      '<p class="profile-card__presence">Deaktiviert</p>',
    );
    expect(card(true)).not.toContain(">Offline<");
    expect(card(false)).not.toContain("Deaktiviert");
    setLocale("en", { persist: false });
    expect(card(true)).toContain(">Deactivated</p>");
  });

  it("names the presence in both languages", () => {
    const words = () =>
      (["o", "i", "d", "x"] as const).map(
        (presence) =>
          /<p class="profile-card__presence">([^<]*)</.exec(
            renderToStaticMarkup(
              <ProfileCardView
                id="u1"
                person={{ name: "Ada", avatar_url: null }}
                presence={presence}
              />,
            ),
          )?.[1],
      );
    expect(words()).toEqual(["Online", "Abwesend", "Nicht stören", "Offline"]);
    setLocale("en", { persist: false });
    expect(words()).toEqual(["Online", "Away", "Do not disturb", "Offline"]);
  });

  it("names each badge with what it means, in their order (GEL-106)", () => {
    const badges = (shown: readonly ProfileBadge[]) => {
      const html = renderToStaticMarkup(
        <ProfileCardView
          id="u1"
          person={{ name: "Ada", avatar_url: null }}
          badges={shown}
        />,
      );
      const row = html.match(
        /<ul class="profile-badges" aria-label="[^"]+">(.*?)<\/ul>/,
      )?.[1];
      return [
        ...(row ?? "").matchAll(
          /role="img" aria-label="([^"]+)" tabindex="0"/g,
        ),
      ].map((match) => match[1]);
    };
    const all: ProfileBadge[] = [
      { kind: "operator" },
      { kind: "owner" },
      { kind: "age", years: 2 },
    ];
    expect(badges(all)).toEqual([
      "Betreiber: Betreibt Gelabber für euch.",
      "Server-Inhaber: Inhaber dieses Servers.",
      "2 Jahre dabei: Das Konto ist mindestens 2 Jahre alt.",
    ]);
    expect(badges([{ kind: "age", years: 1 }])).toEqual([
      "1 Jahr dabei: Das Konto ist mindestens 1 Jahr alt.",
    ]);
    setLocale("en", { persist: false });
    expect(badges(all)).toEqual([
      "Operator: Runs Gelabber for you.",
      "Server owner: Owner of this server.",
      "2-year account: The account is at least 2 years old.",
    ]);
    expect(
      renderToStaticMarkup(
        <ProfileCardView
          id="u1"
          person={{ name: "Ada", avatar_url: null }}
          badges={[]}
        />,
      ),
    ).not.toContain("profile-badges");
  });

  it("leaves unset parts out and falls back to the banner color", () => {
    const html = renderToStaticMarkup(
      <ProfileCardView
        id="u1"
        person={{ name: "Bob", avatar_url: null, banner_color: "#123456" }}
      />,
    );
    expect(html).not.toContain("Über mich");
    expect(html).not.toContain("profile-card__username");
    expect(html).not.toContain("profile-card__status");
    expect(html).not.toContain("profile-card__pronouns");
    expect(html).not.toContain("gel-deco");
    expect(html).not.toContain("<img");
    expect(html).toContain("background:#123456");
  });

  it("never puts an arbitrary stored color into a style", () => {
    const html = renderToStaticMarkup(
      <ProfileCardView
        id="u1"
        person={{
          name: "Eve",
          avatar_url: null,
          accent_color: "red;background:url(https://evil.example/x)",
          banner_color: "url(https://evil.example/y)",
        }}
      />,
    );
    expect(html).not.toContain("evil.example");
  });

  // GEL-87
  describe("about me", () => {
    const about = (bio: string) =>
      renderToStaticMarkup(
        <ProfileCardView
          id="u1"
          person={{ name: "Ada", avatar_url: null, bio }}
        />,
      ).match(/<section class="profile-card__about">.*<\/section>/s)?.[0];

    it("draws inline formatting and links as a message does", () => {
      const html = about(
        "**fett** auf https://example.com/a, [Seite](https://example.org/b) und [bank.example](https://evil.example/)",
      );
      expect(html).toContain("<strong>fett</strong>");
      expect(html).toContain(
        '<a href="https://example.com/a" target="_blank" rel="noopener noreferrer nofollow" class="lr-md-link">https://example.com/a</a>',
      );
      // A masked link names its address on hover, and next to it where
      // its text claims another one.
      expect(html).toContain(
        '<a href="https://example.org/b" target="_blank" rel="noopener noreferrer nofollow" class="lr-md-link" title="https://example.org/b">Seite</a> und',
      );
      expect(html).toContain(
        'title="https://evil.example/">bank.example</a><span class="lr-md-address"> (https://evil.example/)</span>',
      );
    });

    it("keeps headings, lists and mentions as typed, with their line breaks", () => {
      const bio =
        "# Titel\n- Punkt\n<@0b9e4a9c-58e2-4f4e-9d65-9b3b0b8c7d11> @everyone";
      expect(about(bio)).toContain(
        "<p><span># Titel\n- Punkt\n&lt;@0b9e4a9c-58e2-4f4e-9d65-9b3b0b8c7d11&gt; @everyone</span></p>",
      );
    });

    it("never draws a bio of only emoji large", () => {
      expect(about("🎉")).not.toContain("lr-md-jumbo");
    });
  });

  it("ignores decorations it does not know", () => {
    const html = renderToStaticMarkup(
      <AvatarFrame decoration={"crown" as never}>
        <span>avatar</span>
      </AvatarFrame>,
    );
    expect(html).toBe("<span>avatar</span>");
  });

  // GEL-335
  it("draws the effect and the card's frame it knows, and none of a newer server", () => {
    const drawn = (person: object) =>
      renderToStaticMarkup(
        <ProfileCardView
          id="u1"
          person={{ name: "Ada", avatar_url: null, ...person }}
        />,
      );
    const html = drawn({ profile_effect: "stars", card_frame: "double" });
    expect(html).toContain('class="profile-card profile-card--double"');
    expect(html).toContain("card-effect--stars");
    const newer = drawn({ profile_effect: "fireworks", card_frame: "lace" });
    expect(newer).toBe(drawn({}));
  });

  it("draws any frame of a small avatar as a plain ring, and none while its person speaks", () => {
    const frame = (props: { small?: boolean; speaking?: boolean }) =>
      renderToStaticMarkup(
        <AvatarFrame decoration="rainbow" accent="#00aa88" {...props}>
          <span>avatar</span>
        </AvatarFrame>,
      );
    expect(frame({})).toContain('class="gel-deco gel-deco-rainbow"');
    expect(frame({ small: true })).toContain('class="gel-deco gel-deco-plain"');
    expect(frame({ small: true, speaking: true })).toContain(
      'class="gel-deco"',
    );
  });
});

describe("profile card in English", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("names the presence and the bio in English", () => {
    setLocale("en", { persist: false });
    const html = renderToStaticMarkup(
      <ProfileCardView
        id="u1"
        person={{
          name: "Ada",
          avatar_url: null,
          pronouns: null,
          status_text: null,
          bio: "Mathematician.",
          accent_color: null,
          banner_url: null,
          avatar_decoration: null,
        }}
        presence="i"
      />,
    );
    expect(html).toContain("About me");
    expect(html).toContain("Away");
    expect(html).not.toContain("Über mich");
  });
});
