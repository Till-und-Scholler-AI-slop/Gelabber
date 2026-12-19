import { expect, it } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { AttachmentList } from "./Attachments.tsx";
import "./chat.css";

// A file of any type may be a program, so the end of its name must show
// however long it is (GEL-305).
it("shows a long file name whole, with its extension", async () => {
  const filename = `${"Rechnung".repeat(20)}.pdf.exe`;
  await render(
    <div style={{ width: 300 }}>
      <AttachmentList
        attachments={[
          {
            id: "x",
            filename,
            content_type: "application/octet-stream",
            size: 2048,
          },
        ]}
      />
    </div>,
  );
  const name = page.getByText(filename);
  await expect.element(name).toBeVisible();
  const element = name.element();
  expect(element.scrollWidth).toBeLessThanOrEqual(element.clientWidth);
  const row = page.getByRole("link").element().getBoundingClientRect();
  expect(row.width).toBeLessThanOrEqual(300);
  const size = page.getByText("2 KB").element().getBoundingClientRect();
  expect(size.right).toBeLessThanOrEqual(row.right);
});

// GEL-307: the bar of a file that is no picture ran across the whole pane.
it.each([
  ["a file", "application/pdf", ".lr-attachment-file"],
  ["a text file", "text/plain", ".lr-attachment-text"],
  ["a video", "video/mp4", ".lr-attachment-file"],
  ["a sound", "audio/mpeg", ".lr-attachment-file"],
])(
  "draws the upload's progress at the bottom of %s",
  async (_name, content_type, box) => {
    const { container } = await render(
      <div style={{ position: "relative", width: 600, height: 400 }}>
        <AttachmentList
          attachments={[
            {
              id: "tmp:x",
              filename: "protokoll",
              content_type,
              size: 2048,
              upload: "uploading",
              progress: 0.4,
            },
          ]}
        />
      </div>,
    );
    await expect
      .element(page.getByText("Wird hochgeladen … 40 %"))
      .toBeVisible();
    const file = container.querySelector(box)!.getBoundingClientRect();
    const bar = container.querySelector(".lr-attachment-progress")!;
    await Promise.all(bar.getAnimations().map(({ finished }) => finished));
    const drawn = bar.getBoundingClientRect();
    // At the bottom edge, give or take the box's border.
    expect(Math.abs(drawn.left - file.left)).toBeLessThanOrEqual(1);
    expect(Math.abs(file.bottom - drawn.bottom)).toBeLessThanOrEqual(1);
    expect(drawn.height).toBe(3);
    expect(drawn.width / file.width).toBeCloseTo(0.4, 1);
    // Clipped to the box's round corners.
    const clip = bar.closest("a, summary")!;
    expect(getComputedStyle(clip).overflow).toBe("hidden");
  },
);
