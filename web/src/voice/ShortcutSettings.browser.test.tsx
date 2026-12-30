import { afterEach, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { isMac } from "../components/shellShortcuts.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { ShortcutSettings } from "./ShortcutSettings.tsx";

const mac = isMac();
const mod = mac ? "Meta" : "Control";
const row = (name: string) => page.getByRole("group", { name, exact: true });
const assign = (name: string) =>
  userEvent.click(row(name).getByRole("button", { name: `${name}: ` }));
const stored = () => useMediaSettings.getState().shortcuts;
/** The row shows this text, as its keys, "Keine Taste" or that it records. */
const shows = (name: string, text: string) =>
  expect.element(row(name).getByText(text, { exact: true })).toBeVisible();

async function renderPage() {
  await render(
    <>
      <ShortcutSettings />
      <ConfirmHost />
    </>,
  );
}

afterEach(() => resetMediaSettingsForTests());

it("lists the seven call actions with their keys and where they work", async () => {
  await renderPage();
  const rows = page.getByRole("group").elements();
  expect(
    rows.map((group) => group.querySelector(".setting-row__text")?.textContent),
  ).toEqual([
    undefined,
    "Push-to-Talk",
    "Stummschalten",
    "Taub schalten",
    "Kamera",
    "Live gehen oder beenden",
    "Anruf verlassen",
    "Sprachübertragung wechseln",
  ]);
  await shows("Stummschalten", mac ? "⌘⇧M" : "Strg+Umschalt+M");
  await shows("Kamera", "Keine Taste");
  await expect
    .element(page.getByText("Nur solange Gelabber den Fokus hat"))
    .toBeVisible();
});

it("records a combination and keeps it on this device", async () => {
  await renderPage();
  await assign("Kamera");
  await shows("Kamera", "Taste drücken");
  await userEvent.keyboard("{Alt>}{k}{/Alt}");
  await shows("Kamera", mac ? "⌥K" : "Alt+K");
  expect(stored().camera).toEqual({ key: "Alt+KeyK", label: "" });
  expect(
    JSON.parse(localStorage.getItem("gelabber.media")!).state.shortcuts,
  ).toMatchObject({ camera: { key: "Alt+KeyK" } });
});

it("records a modifier key alone for push-to-talk", async () => {
  await renderPage();
  await assign("Push-to-Talk");
  await userEvent.keyboard("{Control}");
  await shows("Push-to-Talk", "Control links");
  expect(stored().pushToTalk).toEqual({ key: "ControlLeft", label: "" });
});

it("cancels with Esc", async () => {
  await renderPage();
  await assign("Kamera");
  await userEvent.keyboard("{Escape}");
  await shows("Kamera", "Keine Taste");
  expect(stored().camera).toBeUndefined();
});

it("refuses a key that would fire while writing, and says why", async () => {
  await renderPage();
  await assign("Kamera");
  await userEvent.keyboard("k");
  await expect
    .element(row("Kamera").getByRole("status"))
    .toHaveTextContent(
      "Dazu gehört Strg, Alt oder Super, sonst löst die Taste beim Schreiben aus. Allein geht nur eine Taste, die nichts schreibt, etwa F1 bis F24 oder Maustaste 4 und 5.",
    );
  await shows("Kamera", "Keine Taste");
  expect(stored().camera).toBeUndefined();
  // And the keys Gelabber uses, by what for.
  await assign("Kamera");
  await userEvent.keyboard(`{${mod}>}{k}{/${mod}}`);
  await expect
    .element(row("Kamera").getByRole("status"))
    .toHaveTextContent(
      "Diese Tasten nutzt Gelabber schon: Server, Kanal oder Unterhaltung öffnen.",
    );
  expect(stored().camera).toBeUndefined();
});

it("moves keys another action has, after asking", async () => {
  await renderPage();
  const muteKeys = `{${mod}>}{Shift>}{m}{/Shift}{/${mod}}`;
  const question = page.getByRole("alertdialog", { name: "Schon belegt" });
  await assign("Kamera");
  await userEvent.keyboard(muteKeys);
  await expect
    .element(question)
    .toHaveAccessibleDescription(
      `${mac ? "⌘⇧M" : "Strg+Umschalt+M"} gehört schon zu „Stummschalten“. Hierher verschieben?`,
    );
  await userEvent.click(question.getByRole("button", { name: "Abbrechen" }));
  await expect.element(question).not.toBeInTheDocument();
  expect(stored()).toEqual({});

  await assign("Kamera");
  await userEvent.keyboard(muteKeys);
  await userEvent.click(question.getByRole("button", { name: "Verschieben" }));
  await shows("Kamera", mac ? "⌘⇧M" : "Strg+Umschalt+M");
  await shows("Stummschalten", "Keine Taste");
  expect(stored()).toEqual({
    camera: { key: `${mac ? "Shift+Meta" : "Control+Shift"}+KeyM`, label: "M" },
    mute: null,
  });
});

it("clears an action's keys, the default's too", async () => {
  await renderPage();
  const clear = row("Taub schalten").getByRole("button", {
    name: /löschen|entfernen|leeren/i,
  });
  await userEvent.click(clear);
  await shows("Taub schalten", "Keine Taste");
  expect(clear.query()).toBeNull();
  expect(stored()).toEqual({ deafen: null });
});
