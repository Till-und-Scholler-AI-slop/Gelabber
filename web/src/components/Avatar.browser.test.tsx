import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { commands, page, userEvent } from "vitest/browser";
import { cleanup, render } from "vitest-browser-react";

import { testGif } from "../auth/testImages.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { Avatar } from "./Avatar.tsx";

const ADA = "0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60";

// GEL-330: an animated avatar shows its first frame, and plays where it is
// looked at: under a mouse or pen, or always in the open profile. Each test
// has addresses of its own, so the browser's image cache never answers.
let run = 0;
const GIF = [...testGif({ frames: 3 })];
const picture = page.getByRole("img", { name: "Avatar von Ada" });
const src = () => picture.element().getAttribute("src");
const requested = async () =>
  (await commands.servedImages()).map((request) => request.url);

/** An uploaded animated avatar: its address, and where it plays. */
async function uploaded({ animationFails = false } = {}) {
  run += 1;
  // The file name of an animated upload is a version-8 UUID.
  const still = `/api/avatars/0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60/7c9e6679-7425-80de-944b-${String(run).padStart(12, "0")}`;
  const animated = `${still}/animated`;
  await commands.serveImages({
    [still]: GIF,
    [animated]: animationFails ? null : GIF,
  });
  return { still, animated };
}

beforeEach(() => {
  useInterfacePreferences.getState().patch({ reducedMotion: false });
});
// The mouse stays where a test left it, and a picture that appears under it
// plays: move it away, and unmount before motion is allowed again.
afterEach(async () => {
  if (picture.query()) await userEvent.unhover(picture);
  await cleanup();
  useInterfacePreferences.getState().patch({ reducedMotion: false });
});

describe("an uploaded animated avatar", () => {
  it("shows the first frame, and loads and plays the animation under the mouse", async () => {
    const { still, animated } = await uploaded();
    await render(<Avatar id={ADA} name="Ada" url={still} />);
    await expect.element(picture).toHaveAttribute("src", still);
    await expect.poll(requested).toEqual([still]);

    await userEvent.hover(picture);
    await expect.element(picture).toHaveAttribute("src", animated);
    await expect.poll(requested).toEqual([still, animated]);

    await userEvent.unhover(picture);
    await expect.element(picture).toHaveAttribute("src", still);
  });

  it("plays at once where it is always shown", async () => {
    const { still, animated } = await uploaded();
    await render(<Avatar id={ADA} name="Ada" url={still} animate="always" />);
    await expect.element(picture).toHaveAttribute("src", animated);
    await expect.poll(requested).toEqual([animated]);
  });

  it("never plays with less motion, not even under the mouse", async () => {
    useInterfacePreferences.getState().patch({ reducedMotion: true });
    const { still } = await uploaded();
    await render(<Avatar id={ADA} name="Ada" url={still} animate="always" />);
    await expect.element(picture).toHaveAttribute("src", still);
    await userEvent.hover(picture);
    await expect.poll(requested).toEqual([still]);
    expect(src()).toBe(still);
  });

  it("does not play under a finger, which has no hover", async () => {
    const { still, animated } = await uploaded();
    await render(<Avatar id={ADA} name="Ada" url={still} />);
    await expect.element(picture).toHaveAttribute("src", still);
    const enter = (pointerType: string) =>
      picture
        .element()
        .dispatchEvent(
          new PointerEvent("pointerover", { bubbles: true, pointerType }),
        );

    enter("touch");
    await expect.poll(requested).toEqual([still]);
    expect(src()).toBe(still);
    // The same event from a pen plays it.
    enter("pen");
    await expect.element(picture).toHaveAttribute("src", animated);
  });

  it("keeps the first frame when the animation cannot be loaded", async () => {
    const { still, animated } = await uploaded({ animationFails: true });
    await render(<Avatar id={ADA} name="Ada" url={still} animate="always" />);
    await expect.poll(requested).toContain(animated);
    await expect.element(picture).toHaveAttribute("src", still);
  });
});

describe("an avatar linked from another site", () => {
  it("is drawn still, loaded without a referrer, and plays under the mouse", async () => {
    run += 1;
    const link = `https://avatars.example/ada-${run}.gif`;
    await commands.serveImages({ [link]: GIF });
    await render(<Avatar id={ADA} name="Ada" url={link} />);
    await expect.poll(requested).toEqual([link]);
    expect((await commands.servedImages())[0]!.referer).toBeNull();
    await expect.element(picture).toBeVisible();
    expect(picture.element().tagName).toBe("CANVAS");

    await userEvent.hover(picture);
    await expect.element(picture).toHaveAttribute("src", link);
    expect(picture.element().tagName).toBe("IMG");
    expect(picture.element().getAttribute("referrerpolicy")).toBe(
      "no-referrer",
    );
  });

  it("shows the animation's first frame, not the one it is at", async () => {
    run += 1;
    // Of this origin, so the canvas can be read back: red, then blue.
    const link = `/avatar-links/ada-${run}.gif`;
    await commands.serveImages({ [link]: GIF });
    await render(<Avatar id={ADA} name="Ada" url={link} />);
    const middle = () => {
      const canvas = picture.element() as HTMLCanvasElement;
      const { data } = canvas
        .getContext("2d")!
        .getImageData(canvas.width / 2, canvas.height / 2, 1, 1);
      return [...data];
    };
    await expect.poll(middle).toEqual([255, 0, 0, 255]);
  });

  it("shows the initials when it cannot be loaded", async () => {
    run += 1;
    const link = `https://avatars.example/gone-${run}.gif`;
    await commands.serveImages({ [link]: null });
    const screen = await render(<Avatar id={ADA} name="Ada" url={link} />);
    await expect.poll(requested).toEqual([link]);
    await expect.element(page.getByText("A", { exact: true })).toBeVisible();
    expect(screen.container.querySelector("canvas, img")).toBeNull();
  });
});
