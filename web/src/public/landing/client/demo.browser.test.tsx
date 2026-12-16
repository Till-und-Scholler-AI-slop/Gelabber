// The app on the landing page (AppDemo.tsx) under the visitor's hands: the
// markup as the page carries it, and the script that makes it answer.
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";

import "../../public.css";
import "../landing.css";
import { landingTextsIn } from "../../text.ts";
import { AppDemo } from "../AppDemo.tsx";
import { demo } from "./demo.ts";

const text = landingTextsIn("en");
const button = (name: string) =>
  page.getByRole("button", { name, exact: true });
const large = () =>
  document.querySelector<HTMLElement>(".ga-live[data-front]")?.dataset.liveOf;

beforeEach(() => {
  document.body.innerHTML = renderToStaticMarkup(
    <AppDemo text={text} label="Gelabber" />,
  );
  demo(document.querySelector("[data-demo]") as HTMLElement);
});

describe("the app on the landing page", () => {
  it("brings the Live you click to the front, and the grid back on a second click", async () => {
    await userEvent.click(button("Show Tom large"));
    await expect
      .element(button("Focus"))
      .toHaveAttribute("aria-pressed", "true");
    expect(large()).toBe("tom");
    await userEvent.click(button("Show Tom large"));
    await expect
      .element(button("Grid"))
      .toHaveAttribute("aria-pressed", "true");
  });

  it("goes live with your own game, and counts it", async () => {
    await userEvent.click(button("Go live"));
    expect(large()).toBe("you");
    await expect
      .element(page.getByText("5 in the channel · 5 live"))
      .toBeVisible();
    await userEvent.click(button("Stop live"));
    await expect
      .element(page.getByText("5 in the channel · 4 live"))
      .toBeVisible();
    expect(large()).toBe("mira");
  });

  it("leaves the cinema with Escape and hands the focus back", async () => {
    await userEvent.click(button("Cinema"));
    await expect.element(button("Leave cinema")).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await expect.element(button("Cinema")).toHaveFocus();
  });

  it("lets you leave the channel and join again", async () => {
    await userEvent.click(button("Leave"));
    await expect
      .element(page.getByText("4 in the channel · 4 live"))
      .toBeVisible();
    await expect.element(button("Join Sofa")).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await expect
      .element(page.getByText("5 in the channel · 4 live"))
      .toBeVisible();
    await expect.element(button("Leave")).toHaveFocus();
  });

  it("opens the other server and moves you into its voice channel", async () => {
    await userEvent.click(button("Night shift"));
    await expect
      .element(button("Night shift"))
      .toHaveAttribute("aria-pressed", "true");
    await userEvent.click(button("Studio Live"));
    await expect
      .element(page.getByText("3 in the channel · 1 live"))
      .toBeVisible();
    await expect.element(page.getByText("Sofa · Living room")).toBeVisible();
    await userEvent.click(button("Join Studio"));
    await expect
      .element(page.getByText("4 in the channel · 1 live"))
      .toBeVisible();
    await expect.element(page.getByText("Studio · Night shift")).toBeVisible();
  });

  it("comes back to the channel you left a server at", async () => {
    await userEvent.click(button("games"));
    await userEvent.click(button("Night shift"));
    await userEvent.click(button("Living room"));
    await expect.element(page.getByPlaceholder("Message #games")).toBeVisible();
  });

  it("answers what you write in a channel", async () => {
    await userEvent.click(button("general"));
    await userEvent.fill(page.getByPlaceholder("Message #general"), "Hello!");
    await userEvent.keyboard("{Enter}");
    await expect.element(page.getByText("Hello!")).toBeVisible();
    await expect
      .element(
        page.getByText(text("demo.answer1", { name: "Mira", room: "Sofa" })),
        { timeout: 5000 },
      )
      .toBeVisible();
  });
});
