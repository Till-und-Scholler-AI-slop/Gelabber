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
