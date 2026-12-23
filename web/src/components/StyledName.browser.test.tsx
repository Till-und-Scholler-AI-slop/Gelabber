// How a styled name looks in each theme (GEL-82): the CSS of
// styledName.css against the tokens of theme/model.ts, in a real browser.

import { afterEach, describe, expect, it } from "vitest";
import { cdp, page } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { PLAIN_NAME, type NameStyle } from "../people/nameStyle.ts";
import { PALETTE_COLORS } from "../servers/roles.ts";
import type { PaletteColor } from "../servers/types.ts";
import {
  contrast,
  contrastFloors,
  derivedColors,
  ROLE_HEX,
  type ThemeDefinition,
} from "../theme/model.ts";
import { BUILTIN_THEMES } from "../theme/presets.ts";
import { applyDefinition } from "../theme/theme.ts";
import { StyledName } from "./StyledName.tsx";

const dark = BUILTIN_THEMES.find((theme) => theme.id === "dark")!;
// Its panel reads only some colours: green, yellow, lime and teal.
const custom: ThemeDefinition = {
  ...dark,
  id: "custom-00000000-0000-4000-8000-000000000000",
  colors: { ...dark.colors, panel: "#3a3a44" },
};
const THEMES = [...BUILTIN_THEMES, custom];

const PAIRS = PALETTE_COLORS.flatMap((a) =>
  PALETTE_COLORS.filter((b) => b !== a).map((b) => [a, b] as const),
);

function reads(theme: ThemeDefinition, color: PaletteColor): boolean {
  const c = theme.colors;
  return [c.background, c.panel, c.surface, derivedColors(theme).hover].every(
    (bg) => contrast(ROLE_HEX[color], bg) >= contrastFloors(theme).text,
  );
}

// A transparent colour, as Chromium writes the result of `color-mix`.
const CLEAR = /^color\(srgb 0 0 0 \/ 0\)$/;

const rgb = (hex: string) =>
  `rgb(${[1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)).join(", ")})`;

function names(styles: { key: string; style: NameStyle }[]) {
  return (
    <ul style={{ color: "var(--lr-text)" }}>
      {styles.map(({ key, style }) => (
        <li key={key} data-name={key}>
          <StyledName style={style}>{key}</StyledName>
        </li>
      ))}
    </ul>
  );
}

const part = (key: string, selector: string) =>
  document.querySelector<HTMLElement>(`[data-name="${key}"] ${selector}`);

afterEach(async () => {
  await cdp().send("Emulation.setEmulatedMedia", { features: [] });
});

describe("StyledName (GEL-82)", () => {
  it.each(THEMES.map((theme) => [theme.id, theme] as const))(
    "draws a gradient in %s only where both ends read, else plain with the first colour's dot",
    async (_, theme) => {
      applyDefinition(theme, false, { remember: false });
      await render(
        names(
          PAIRS.map(([a, b]) => ({
            key: `${a}-${b}`,
            style: {
              ...PLAIN_NAME,
              paint: { kind: "role", color: a, color2: b },
            },
          })),
        ),
      );
      await expect.element(page.getByText("amber-blue")).toBeVisible();
      for (const [a, b] of PAIRS) {
        const text = part(`${a}-${b}`, ".styled-name__text")!;
        const dot = part(`${a}-${b}`, ".styled-name__dot")!;
        const drawn = getComputedStyle(text);
        if (reads(theme, a) && reads(theme, b)) {
          expect(drawn.backgroundImage).toBe(
            `linear-gradient(90deg, ${rgb(ROLE_HEX[a])}, ${rgb(ROLE_HEX[b])})`,
          );
          expect(drawn.color).toMatch(CLEAR);
          expect(getComputedStyle(dot).display).toBe("none");
        } else {
          expect(drawn.backgroundImage).toBe("none");
          expect(drawn.color).toBe(rgb(theme.colors.text));
          expect(getComputedStyle(dot).display).toBe("inline-block");
          expect(getComputedStyle(dot).backgroundColor).toBe(rgb(ROLE_HEX[a]));
        }
      }
    },
  );

  it.each(THEMES.map((theme) => [theme.id, theme] as const))(
    "draws a personal colour in %s only where it reads, and never a dot",
    async (_, theme) => {
      applyDefinition(theme, false, { remember: false });
      await render(
        names(
          PALETTE_COLORS.map((color) => ({
            key: color,
            style: { ...PLAIN_NAME, paint: { kind: "own", color } },
          })),
        ),
      );
      await expect.element(page.getByText("amber")).toBeVisible();
      for (const color of PALETTE_COLORS) {
        expect(getComputedStyle(part(color, ".styled-name__text")!).color).toBe(
          rgb(reads(theme, color) ? ROLE_HEX[color] : theme.colors.text),
        );
        expect(part(color, ".styled-name__dot")).toBeNull();
      }
    },
  );

  it("sets the name in its font, and not the icon after it", async () => {
    applyDefinition(dark, false, { remember: false });
    await render(
      names(
        (["italic", "bold", "light"] as const).map((font) => ({
          key: font,
          style: {
            font,
            paint: { kind: "plain" },
            icon: { emoji: "🛡️", role: `Wache ${font}` },
          },
        })),
      ),
    );
    await expect.element(page.getByText("italic")).toBeVisible();
    const look = (key: string) =>
      getComputedStyle(part(key, ".styled-name__text")!);
    expect(look("italic").fontStyle).toBe("italic");
    expect(look("bold").fontWeight).toBe("800");
    expect(look("light").fontWeight).toBe("300");
    expect(getComputedStyle(part("italic", "[role=img]")!).fontStyle).toBe(
      "normal",
    );
  });

  it("reads the icon out as the role's name", async () => {
    applyDefinition(dark, false, { remember: false });
    const screen = await render(
      <StyledName
        style={{
          ...PLAIN_NAME,
          paint: { kind: "role", color: "blue", color2: null },
          icon: { emoji: "🛡️", role: "Moderation" },
        }}
      >
        Ada
      </StyledName>,
    );
    await expect
      .element(screen.getByRole("img", { name: "Moderation" }))
      .toHaveTextContent("🛡️");
  });

  it.each([
    ["prefers-contrast", "more"],
    ["forced-colors", "active"],
  ])("draws names plain under %s: %s", async (name, value) => {
    applyDefinition(dark, false, { remember: false });
    await cdp().send("Emulation.setEmulatedMedia", {
      features: [{ name, value }],
    });
    await render(
      names([
        {
          key: "gradient",
          style: {
            font: "bold",
            paint: { kind: "role", color: "blue", color2: "violet" },
            icon: null,
          },
        },
        {
          key: "own",
          style: { ...PLAIN_NAME, paint: { kind: "own", color: "teal" } },
        },
      ]),
    );
    await expect.element(page.getByText("gradient")).toBeVisible();
    const gradient = getComputedStyle(part("gradient", ".styled-name__text")!);
    expect(gradient.backgroundImage).toBe("none");
    expect(gradient.color).not.toMatch(CLEAR);
    expect(gradient.fontWeight).toBe("400");
    expect(
      getComputedStyle(part("gradient", ".styled-name__dot")!).display,
    ).toBe("none");
    expect(getComputedStyle(part("own", ".styled-name__text")!).color).not.toBe(
      rgb(ROLE_HEX.teal),
    );
  });
});
