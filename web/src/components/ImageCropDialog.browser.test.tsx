import { useState } from "react";
import { expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { AVATAR_TARGET, type CropRect } from "../auth/avatarImage.ts";
import { ImageCropDialog } from "./ImageCropDialog.tsx";

/** A 400×300 picture, open in the dialog as the avatar. */
async function show() {
  const canvas = new OffscreenCanvas(400, 300);
  canvas.getContext("2d")!.fillRect(0, 0, 400, 300);
  const image = await createImageBitmap(canvas);
  const applied: CropRect[] = [];
  const cancelled = vi.fn();
  function Harness() {
    const [open, setOpen] = useState(true);
    return (
      <ImageCropDialog
        image={open ? image : null}
        target={AVATAR_TARGET}
        onApply={(crop) => {
          applied.push(crop);
          setOpen(false);
        }}
        onCancel={() => {
          cancelled();
          setOpen(false);
        }}
      />
    );
  }
  await render(<Harness />);
  const dialog = page.getByRole("dialog", { name: "Bild zuschneiden" });
  const stage = dialog.getByRole("group", { name: "Bildausschnitt" });
  await expect.element(stage).toHaveFocus();
  return { dialog, stage, applied, cancelled };
}

it("cancels on Esc without applying", async () => {
  const { dialog, applied, cancelled } = await show();
  await userEvent.keyboard("{Escape}");
  await expect.element(dialog).not.toBeInTheDocument();
  expect(cancelled).toHaveBeenCalledOnce();
  expect(applied).toEqual([]);
});

it("applies the centred crop on Enter", async () => {
  const { applied, cancelled } = await show();
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() => applied)
    .toEqual([{ x: 50, y: 0, width: 300, height: 300 }]);
  expect(cancelled).not.toHaveBeenCalled();
});

it("zooms by 1.25 on + and moves by 5 % of the mask on an arrow key", async () => {
  const { dialog, applied } = await show();
  // 300 / 1.25 = 240 source pixels, still centred on (200, 150).
  await userEvent.keyboard("+");
  await expect
    .element(dialog.getByRole("slider", { name: "Zoom" }))
    .toHaveValue("1.25");
  // The image moves right: the crop 5 % of its width (12) to the left.
  await userEvent.keyboard("{ArrowRight}");
  await dialog.getByRole("button", { name: "Anwenden" }).click();
  expect(applied).toEqual([
    {
      x: expect.closeTo(68),
      y: expect.closeTo(30),
      width: expect.closeTo(240),
      height: expect.closeTo(240),
    },
  ]);
});

it("moves the image with the pointer", async () => {
  const { dialog, stage, applied } = await show();
  // The avatar mask is 240 px of a 400 px stage and shows 300 source
  // pixels: a tenth of its width is 30 of them.
  const box = stage.element().getBoundingClientRect();
  const tenth = (24 * box.width) / 400;
  await userEvent.dragAndDrop(stage, stage, {
    sourcePosition: { x: box.width / 2, y: box.height / 2 },
    targetPosition: { x: box.width / 2 - tenth, y: box.height / 2 },
  });
  // Dragged left: the crop moves 30 source pixels to the right.
  await dialog.getByRole("button", { name: "Anwenden" }).click();
  expect(applied).toEqual([
    {
      x: expect.closeTo(80),
      y: 0,
      width: 300,
      height: 300,
    },
  ]);
});

// The mask is placed in the page's pixels, the pointer measured in the
// window's; a larger text size makes them differ (GEL-259).
it("keeps the mask in the middle and under the pointer at a larger text size", async () => {
  document.documentElement.style.zoom = "1.25";
  try {
    const { dialog, stage, applied } = await show();
    const box = stage.element().getBoundingClientRect();
    const mask = () =>
      document.querySelector(".image-crop__mask")!.getBoundingClientRect();
    await expect
      .poll(() => mask().x + mask().width / 2)
      .toBeCloseTo(box.x + box.width / 2, 0);
    const tenth = mask().width / 10;
    await userEvent.dragAndDrop(stage, stage, {
      sourcePosition: { x: box.width / 2, y: box.height / 2 },
      targetPosition: { x: box.width / 2 - tenth, y: box.height / 2 },
    });
    await dialog.getByRole("button", { name: "Anwenden" }).click();
    expect(Math.abs(applied[0]!.x - 80)).toBeLessThan(1);
  } finally {
    document.documentElement.style.zoom = "";
  }
});
