// GEL-335: the card's effect, frame and tint as the browser draws them.
import { afterEach, describe, expect, it } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { BUILTIN_THEMES } from "../theme/presets.ts";
import { applyDefinition, useShownTheme } from "../theme/theme.ts";
import { ProfileCardView, type CardPerson } from "./ProfileCard.tsx";

const card = (person: Partial<CardPerson>, preview = false) => (
  <ProfileCardView
    id="u1"
    preview={preview}
    person={{
      name: "Ada",
      username: "ada",
      avatar_url: null,
      accent_color: "#3366cc",
      bio: "Mathematikerin.",
      ...person,
    }}
  />
);
const animations = () =>
  page.getByTestId("card-effect").element().getAnimations({ subtree: true });

afterEach(() => {
  useInterfacePreferences.setState({ reducedMotion: false });
  useShownTheme.setState({ theme: null });
});

describe("a profile effect", () => {
  it("runs once for at most three seconds and takes no clicks", async () => {
    for (const profile_effect of ["shimmer", "stars", "confetti"] as const) {
      const screen = await render(card({ profile_effect }));
      const running = animations();
      expect(running.length).toBeGreaterThan(0);
      for (const animation of running) {
        const timing = animation.effect!.getComputedTiming();
        expect(timing.iterations).toBe(1);
        expect(timing.endTime).toBeLessThanOrEqual(3000);
      }
      const layer = page.getByTestId("card-effect").element();
      expect(getComputedStyle(layer).pointerEvents).toBe("none");
      await screen.unmount();
    }
  });

  it("rests as a still picture with reduced motion and in the editor's preview", async () => {
    const screen = await render(card({ profile_effect: "stars" }, true));
    expect(animations()).toEqual([]);
    const star = page.getByTestId("card-effect").element().firstElementChild!;
    expect(getComputedStyle(star).opacity).toBe("1");
    expect(star.getBoundingClientRect().width).toBeGreaterThan(0);
    useInterfacePreferences.setState({ reducedMotion: true });
    await screen.rerender(card({ profile_effect: "stars" }));
    expect(animations()).toEqual([]);
  });

  it("rests clear of the text on a narrow card", async () => {
    await page.viewport(300, 600);
    for (const profile_effect of ["stars", "confetti"] as const) {
      const screen = await render(card({ profile_effect }, true));
      const name = page.getByRole("heading", { name: "Ada" }).element();
      const top = name.getBoundingClientRect().top;
      for (const piece of page.getByTestId("card-effect").element().children)
        expect(piece.getBoundingClientRect().bottom).toBeLessThanOrEqual(top);
      await screen.unmount();
    }
  });
});

describe("a card in the accent colour", () => {
  it("mixes it into background and border, and only when switched on", async () => {
    const theme = BUILTIN_THEMES.find((one) => one.mode === "dark")!;
    applyDefinition(theme, false, { remember: false });
    const screen = await render(card({}));
    const colors = () => {
      const style = getComputedStyle(
        screen.container.querySelector(".profile-card")!,
      );
      return [style.backgroundColor, style.borderTopColor];
    };
    const plain = colors();
    await screen.rerender(card({ card_tinted: true }));
    const tinted = colors();
    expect(tinted[0]).not.toBe(plain[0]);
    expect(tinted[1]).not.toBe(plain[1]);
    await screen.rerender(card({ card_tinted: true, accent_color: null }));
    expect(colors()).toEqual(plain);
  });

  it("falls back to the colours of a theme people made whose text barely reads", async () => {
    const own = {
      ...BUILTIN_THEMES[0]!,
      id: "custom-faint",
      mode: "dark" as const,
      colors: {
        ...BUILTIN_THEMES[0]!.colors,
        panel: "#202020",
        text: "#858585",
      },
    };
    applyDefinition(own, false, { remember: false });
    const screen = await render(
      card({ card_tinted: true, accent_color: "#ffffff" }),
    );
    expect(
      getComputedStyle(screen.container.querySelector(".profile-card")!)
        .backgroundColor,
    ).toBe("rgb(32, 32, 32)");
  });
});
