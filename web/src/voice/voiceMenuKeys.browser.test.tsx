// The voice menus by keys: with the focus on no entry, Up goes to the last
// entry and Down to the first (GEL-960).

import type { ReactNode } from "react";
import { expect, it } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { LiveMenuItems } from "../components/VoiceControls.tsx";
import "../components/ui/ui.css";
import { PictureMenu } from "./PictureMenu.tsx";

const MENUS: [name: string, menu: ReactNode, first: string, last: string][] = [
  ["Live gehen", <LiveMenuItems canLive />, "Live gehen", "Ton mitsenden"],
  [
    "Bildqualität",
    <PictureMenu liveOwner="jonas" picture={undefined} name="Jonas" />,
    "Wie gesendet",
    "Flüssig",
  ],
];

it.each(MENUS)(
  "goes into the menu %s from either end",
  async (name, element, first, last) => {
    await render(element);
    if (name === "Bildqualität") await page.getByRole("button").click();
    const menu = page.getByRole("menu", { name }).element() as HTMLElement;
    const press = (key: string) => {
      (document.activeElement as HTMLElement).blur();
      menu.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
      return document.activeElement?.textContent;
    };
    expect(press("ArrowUp")).toContain(last);
    expect(press("ArrowDown")).toContain(first);
  },
);
