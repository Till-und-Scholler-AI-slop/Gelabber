import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { loadEmojiTitles, resetEmojiTitlesForTests } from "./emojiTitles.ts";
import { MessageContent } from "./MessageContent.tsx";

const html = (content: string, interactive = true) =>
  renderToStaticMarkup(
    <MessageContent content={content} interactive={interactive} />,
  );

describe("message content", () => {
  it("opens links in a new tab without opener or referrer", () => {
    expect(html("see https://example.com/x")).toContain(
      '<a href="https://example.com/x" target="_blank" rel="noopener noreferrer nofollow" class="lr-md-link">https://example.com/x</a>',
    );
  });

  it("opens links to this app's pages in place, and other sites in a tab", () => {
    vi.stubGlobal("location", new URL("https://chat.example/d/friends"));
    try {
      const own = "https://chat.example/s/abc/c/def?m=ghi";
      expect(html(`see ${own}`)).toContain(
        `<a href="${own}" class="lr-md-link">${own}</a>`,
      );
      // Another instance, and what the app does not answer itself.
      for (const other of [
        "https://other.example/s/abc/c/def",
        "https://chat.example/api/servers",
      ])
        expect(html(`see ${other}`)).toContain(
          `<a href="${other}" target="_blank" rel="noopener noreferrer nofollow" class="lr-md-link">`,
        );
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("opens mail links in place, not in an empty tab", () => {
    expect(html("<mailto:a@example.com>")).toContain(
      '<a href="mailto:a@example.com" class="lr-md-link">',
    );
  });

  it("keeps links in a hidden spoiler out of reach until revealed", () => {
    const out = html("||see https://example.com||");
    expect(out).toContain(
      '<span class="lr-md-spoiler" role="button" tabindex="0" aria-label="Spoiler anzeigen"><span aria-hidden="true" inert="">',
    );
  });

  it("colours code in a known language, in search hits too", () => {
    const code = '<span class="lr-code-keyword">const </span>a';
    expect(html("```js\nconst a\n```")).toContain(
      `<code data-lang="js">${code}</code>`,
    );
    expect(html("```js\nconst a\n```", false)).toContain(
      `<code>${code}</code>`,
    );
    for (const lang of ["brainfuck\n", ""])
      expect(html(`\`\`\`${lang}const a\`\`\``)).toMatch(
        /<code[^>]*>const a<\/code>/,
      );
  });

  it("escapes HTML instead of rendering it", () => {
    const out = html('<img src=x onerror="alert(1)"> **<b>x</b>**');
    expect(out).not.toContain("<img");
    expect(out).not.toContain("<b>");
    expect(out).toContain("&lt;img");
    expect(out).toContain("<strong>&lt;b&gt;x&lt;/b&gt;</strong>");
  });

  it("renders code blocks with a copy button and keeps their text as is", () => {
    const out = html("```js\n**x** https://a.example\n```");
    // Besides its colours.
    expect(out.replace(/<span class="lr-code-\w+">|<\/span>/g, "")).toContain(
      '<code data-lang="js">**x** https://a.example</code>',
    );
    expect(out).toMatch(/<button[^>]*>.*<span>Kopieren<\/span>.*<\/button>/);
    expect(out).not.toContain("<a ");
  });

  it("uses the mention renderer and falls back to the raw token", () => {
    const id = "0f8fad5b-d9cb-469f-a165-70867728950e";
    expect(html(`hi <@${id}>`)).toContain(`&lt;@${id}&gt;`);
    expect(
      renderToStaticMarkup(
        <MessageContent
          content={`hi <@${id}>`}
          renderMention={(part) =>
            part.type === "mention" ? <b>@{part.userId.slice(0, 4)}</b> : null
          }
        />,
      ),
    ).toContain("<b>@0f8f</b>");
    expect(html("an @everyone und @here")).toContain(
      "an <span>@everyone</span> und <span>@here</span>",
    );
    expect(
      renderToStaticMarkup(
        <MessageContent
          content="@here"
          renderMention={(part) => <b>{part.type}</b>}
        />,
      ),
    ).toContain("<b>here</b>");
  });

  it("has no links or buttons when it sits inside a button", () => {
    const out = html("https://a.example ||x|| ```\ncode\n```", false);
    expect(out).not.toContain("<a ");
    expect(out).not.toContain("<button");
    expect(out).not.toContain("<div");
    expect(out).not.toContain('role="button"');
  });

  it("marks searched words in the text, never in spoilers, code or links", () => {
    const out = renderToStaticMarkup(
      <MessageContent
        content="**Snacks** ||snacks|| `snacks` https://snacks.example snacksbar"
        interactive={false}
        highlight={["snacks"]}
      />,
    );
    expect(out.match(/<mark /g)).toHaveLength(1);
    expect(out).toContain(
      '<strong><mark class="lr-search-mark">Snacks</mark></strong>',
    );
  });

  it("hides spoilers until they are clicked", () => {
    expect(html("||secret||")).toContain(
      '<span class="lr-md-spoiler" role="button" tabindex="0" aria-label="Spoiler anzeigen"><span aria-hidden="true" inert="">secret</span></span>',
    );
  });
});

describe("headings, lists and links with their own text (GEL-333)", () => {
  it("draws headings below the page's own, and small text", () => {
    expect(html("# Eins\n### **Drei**\n-# klein")).toBe(
      '<h3 class="lr-md-heading lr-md-h1">Eins</h3>' +
        '<h5 class="lr-md-heading lr-md-h3"><strong>Drei</strong></h5>' +
        '<span class="lr-md-subtext">klein</span>',
    );
  });

  it("draws lists, with a list in an item, from the number typed", () => {
    expect(html("- a\n  3. b\n  4. c\n- d")).toBe(
      '<ul class="lr-md-list"><li class="lr-md-item">a' +
        '<ol class="lr-md-list lr-md-numbers" start="3">' +
        '<li class="lr-md-item">b</li><li class="lr-md-item">c</li></ol></li>' +
        '<li class="lr-md-item">d</li></ul>',
    );
  });

  it("names the address of a link with its own text on hover", () => {
    expect(html("[die Regeln](https://a.example/rules)")).toContain(
      '<a href="https://a.example/rules" target="_blank" rel="noopener noreferrer nofollow" class="lr-md-link" title="https://a.example/rules">die Regeln</a>',
    );
  });

  it("shows the real address beside a text that names another one", () => {
    const out = html("[https://bank.example](https://evil.example/login)");
    expect(out).toContain(
      '<span class="lr-md-address"> (https://evil.example/login)</span>',
    );
    // In a search hit, too.
    expect(
      html("[https://bank.example](https://evil.example/login)", false),
    ).toContain("(https://evil.example/login)");
  });

  it("has no block elements when it sits inside a button", () => {
    expect(html("# a\n2. b\n-# c", false)).not.toMatch(/<(h\d|ul|ol|li)\b/);
  });
});

describe("emoji in message content (GEL-177)", () => {
  afterEach(() => {
    resetEmojiTitlesForTests();
    setLocale("de", { persist: false });
  });

  it("draws a message of only emoji large", () => {
    expect(html("👍 🎉")).toContain('<span class="lr-md-jumbo">');
    for (const out of [
      html("👍 ok"),
      html("👍".repeat(28)),
      html("**👍**"),
      html("👍", false),
    ])
      expect(out).not.toContain("lr-md-jumbo");
  });

  it("wraps each emoji in the text, and only there", () => {
    expect(html("Hallo 👍!")).toContain(
      'Hallo <span class="lr-emoji">👍</span>!',
    );
    expect(html("**👍**")).toContain(
      '<strong><span class="lr-emoji">👍</span></strong>',
    );
    for (const out of [
      html("`👍`"),
      html("👍", false),
      html("https://example.com/👍"),
    ])
      expect(out).not.toContain("lr-emoji");
  });

  it("names an emoji once the names are loaded, in the interface's language", async () => {
    expect(html("👍")).not.toContain("title=");
    await loadEmojiTitles("de");
    expect(html("👍")).toContain(
      '<span class="lr-emoji" title=":daumen_hoch:">👍</span>',
    );
    setLocale("en", { persist: false });
    await loadEmojiTitles("en");
    expect(html("👍")).toContain('title=":thumbs_up:"');
    expect(html("👨‍👩‍👧‍👦")).toContain('title=":family_man_woman_girl_boy:"');
  });

  it("keeps emoji in a hidden spoiler unnamed", async () => {
    await loadEmojiTitles("de");
    expect(html("||👍||")).toContain(
      'inert=""><span class="lr-emoji">👍</span></span>',
    );
    expect(html("||👍||")).not.toContain("title=");
  });
});
