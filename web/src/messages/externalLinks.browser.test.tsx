// Links to other sites ask before they open (GEL-161).
import {
  afterEach,
  beforeEach,
  expect,
  it,
  vi,
  type MockInstance,
} from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useConfirm } from "../components/confirm.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { LinkPreviews } from "../components/LinkPreviews.tsx";
import { useTrustedDomains } from "./externalLinks.tsx";
import { MessageContent } from "./MessageContent.tsx";

const STORAGE_KEY = "gelabber.trustedDomains";
const other = "https://www.example.com/a?b=c";

/** Hrefs of the clicks the page left to the browser; none is followed. */
let followed: string[] = [];
function recordFollowed(event: MouseEvent) {
  const link = (event.target as Element).closest("a");
  if (!link) return;
  if (!event.defaultPrevented) followed.push(link.href);
  event.preventDefault();
}

let open: MockInstance<typeof window.open>;

beforeEach(() => {
  localStorage.removeItem(STORAGE_KEY);
  useTrustedDomains.setState({ domains: [] });
  followed = [];
  document.addEventListener("click", recordFollowed);
  open = vi.spyOn(window, "open").mockReturnValue(null);
});

afterEach(() => {
  // A question left open would greet the next test.
  const pending = useConfirm.getState().pending;
  if (pending) useConfirm.getState().answer(pending.id, false);
  document.removeEventListener("click", recordFollowed);
  vi.restoreAllMocks();
});

async function renderMessage(content: string) {
  return render(
    <>
      <MessageContent content={content} />
      <ConfirmHost />
    </>,
  );
}

const dialog = () =>
  page.getByRole("alertdialog", { name: "Gelabber verlassen?" });

it("asks before a link to another site opens, showing its address", async () => {
  await renderMessage(`see ${other}`);
  await userEvent.click(page.getByRole("link", { name: other }));
  await expect.element(dialog()).toBeVisible();
  expect(dialog().element().textContent).toContain(other);
  // The host stands out from the rest of the address.
  expect(dialog().element().querySelector("strong")?.textContent).toBe(
    "www.example.com",
  );
  await expect
    .element(
      dialog().getByRole("checkbox", { name: "example.com immer vertrauen" }),
    )
    .not.toBeChecked();
  expect(followed).toEqual([]);
  expect(open).not.toHaveBeenCalled();
});

it("opens the link on Enter, without trusting its domain", async () => {
  await renderMessage(`see ${other}`);
  await userEvent.click(page.getByRole("link", { name: other }));
  await expect.element(dialog()).toBeVisible();
  await userEvent.keyboard("{Enter}");
  await expect.element(dialog()).not.toBeInTheDocument();
  expect(open).toHaveBeenCalledWith(other, "_blank", "noopener,noreferrer");
  expect(localStorage.getItem(STORAGE_KEY)).toBeNull();
});

it("opens nothing on Escape", async () => {
  await renderMessage(`see ${other}`);
  // From the keyboard, the way a link opens with Enter.
  (page.getByRole("link", { name: other }).element() as HTMLElement).focus();
  await userEvent.keyboard("{Enter}");
  await expect.element(dialog()).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect.element(dialog()).not.toBeInTheDocument();
  expect(open).not.toHaveBeenCalled();
  expect(followed).toEqual([]);
});

it("trusts the domain when the box is checked, and asks no more", async () => {
  await renderMessage(`see ${other} and https://EXAMPLE.com/x`);
  await userEvent.click(page.getByRole("link", { name: other }));
  await userEvent.click(page.getByRole("checkbox"));
  await userEvent.click(page.getByRole("button", { name: "Link öffnen" }));
  expect(open).toHaveBeenCalledWith(other, "_blank", "noopener,noreferrer");
  expect(JSON.parse(localStorage.getItem(STORAGE_KEY)!)).toEqual([
    "example.com",
  ]);
  await expect.element(dialog()).not.toBeInTheDocument();
  await userEvent.click(
    page.getByRole("link", { name: "https://EXAMPLE.com/x" }),
  );
  expect(followed).toEqual(["https://example.com/x"]);
  expect(dialog().query()).toBeNull();
});

it("leaves middle and Ctrl clicks to the browser", async () => {
  await renderMessage(`see ${other}`);
  const link = page.getByRole("link", { name: other });
  await userEvent.click(link, { modifiers: ["ControlOrMeta"] });
  expect(followed).toEqual([other]);
  expect(dialog().query()).toBeNull();
});

it("opens a link to this instance without asking", async () => {
  const own = `${location.origin}/s/abc/c/def`;
  await renderMessage(`see ${own}`);
  await userEvent.click(page.getByRole("link", { name: own }));
  expect(followed).toEqual([own]);
  expect(dialog().query()).toBeNull();
});

it("opens a file of this instance without asking", async () => {
  const file = `${location.origin}/api/uploads/report.pdf`;
  await renderMessage(`see ${file}`);
  await userEvent.click(page.getByRole("link", { name: file }));
  expect(followed).toEqual([file]);
  expect(dialog().query()).toBeNull();
});

it("asks before the page of a link preview opens", async () => {
  await render(
    <>
      <LinkPreviews
        messageId="m"
        previews={[{ url: other, title: "Beispiel" }]}
        canRemove={false}
      />
      <ConfirmHost />
    </>,
  );
  await userEvent.click(page.getByRole("link", { name: "Beispiel" }));
  await expect.element(dialog()).toBeVisible();
  expect(followed).toEqual([]);
});
