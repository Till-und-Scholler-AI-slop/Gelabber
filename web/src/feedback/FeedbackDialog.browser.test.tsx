import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sending = vi.hoisted(() => ({
  mutate: vi.fn(),
  /** What the dialog runs once the server took the feedback. */
  onSent: undefined as (() => void) | undefined,
  /** The status says the server takes diagnostics (v0.25). */
  diagnostics: true,
}));
vi.mock("./queries.ts", () => ({
  useFeedbackStatus: () => ({
    data: {
      enabled: true,
      unread: 0,
      ...(sending.diagnostics ? { diagnostics: true } : {}),
    },
  }),
  useSendFeedback: (onSent: () => void) => {
    sending.onSent = onSent;
    return { isPending: false, mutate: sending.mutate };
  },
  useFeedbackSending: () => false,
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => () => Promise.resolve(),
}));

import "../index.css";
import {
  noteDiagnosticEvent,
  resetDiagnostics,
  type DiagnosticExport,
} from "../voice/diagnostics.ts";
import { OS_NAMES } from "../auth/devices.ts";
import {
  clearFeedbackDraft,
  closeFeedbackDialog,
  openFeedbackDialog,
  updateFeedbackDraft,
} from "./dialogStore.ts";
import { FeedbackDialog } from "./FeedbackDialog.tsx";
import type { FeedbackContext } from "./types.ts";

beforeEach(() => {
  sending.mutate.mockReset();
  sending.diagnostics = true;
  resetDiagnostics();
  closeFeedbackDialog();
  clearFeedbackDraft();
});

async function renderDialog() {
  const screen = await render(
    <>
      <button type="button" onClick={openFeedbackDialog}>
        Feedback geben
      </button>
      <FeedbackDialog />
    </>,
  );
  const opener = screen.getByRole("button", { name: "Feedback geben" });
  const dialog = page.getByRole("dialog", { name: "Feedback geben" });
  const text = dialog.getByRole("textbox", { name: "Deine Nachricht" });
  return { opener, dialog, text };
}

/** What the one send carried. */
function sent() {
  expect(sending.mutate).toHaveBeenCalledOnce();
  return sending.mutate.mock.calls[0]![0] as {
    kind: string;
    text: string;
    image: File | null;
    diagnostics: DiagnosticExport | null;
    context: FeedbackContext;
  };
}

describe("feedback dialog", () => {
  it("opens over the page and hands focus back on Esc, keeping the draft", async () => {
    const { opener, dialog, text } = await renderDialog();
    await userEvent.click(opener);
    await expect.element(dialog).toBeVisible();
    await userEvent.fill(text, "Halbfertig");
    await userEvent.keyboard("{Escape}");
    await expect.element(dialog).not.toBeInTheDocument();
    expect(document.activeElement).toBe(opener.element());

    await userEvent.click(opener);
    await expect.element(text).toHaveValue("Halbfertig");
  });

  it("sends nothing without a text and says why at the field", async () => {
    const { opener, dialog, text } = await renderDialog();
    await userEvent.click(opener);
    for (const typed of ["", "   "]) {
      await userEvent.fill(text, typed);
      await userEvent.click(dialog.getByRole("button", { name: "Senden" }));
      await expect
        .element(text)
        .toHaveAccessibleDescription(/Schreib ein paar Worte\./);
      await expect.element(text).toHaveAttribute("aria-invalid", "true");
    }
    expect(sending.mutate).not.toHaveBeenCalled();
  });

  it("sends the kind chosen by arrow key and the text, then closes empty", async () => {
    const { opener, dialog, text } = await renderDialog();
    await userEvent.click(opener);
    const kinds = dialog.getByRole("radiogroup", { name: "Worum geht es?" });
    await userEvent.click(kinds.getByRole("radio", { name: "Idee" }));
    await userEvent.keyboard("{ArrowRight}");
    await expect
      .element(kinds.getByRole("radio", { name: "Problem" }))
      .toHaveAttribute("aria-checked", "true");
    expect(document.activeElement).toBe(
      kinds.getByRole("radio", { name: "Problem" }).element(),
    );
    await expect
      .element(text)
      .toHaveAttribute(
        "placeholder",
        "Was ist passiert, und was hättest du erwartet?",
      );

    await userEvent.fill(text, "Der Ton bricht ab.");
    await userEvent.click(dialog.getByRole("button", { name: "Senden" }));
    expect(sent()).toMatchObject({
      kind: "problem",
      text: "Der Ton bricht ab.",
      image: null,
    });

    sending.onSent?.();
    await expect.element(dialog).not.toBeInTheDocument();
    await userEvent.click(opener);
    await expect.element(text).toHaveValue("");
  });

  it("attaches a pasted picture and sends it along", async () => {
    const { opener, dialog, text } = await renderDialog();
    await userEvent.click(opener);
    await userEvent.fill(text, "Siehe Bild");
    const data = new DataTransfer();
    data.items.add(
      new File([new Uint8Array([137, 80, 78, 71])], "shot.png", {
        type: "image/png",
      }),
    );
    text.element().dispatchEvent(
      new ClipboardEvent("paste", {
        clipboardData: data,
        bubbles: true,
        cancelable: true,
      }),
    );
    await expect
      .element(dialog.getByRole("img", { name: "Angehängtes Bild" }))
      .toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "Senden" }));
    expect(sent().image?.name).toBe("shot.png");
  });
});

describe("the last call's diagnostics", () => {
  const called = (detail = "camera") =>
    noteDiagnosticEvent({ kind: "stream-start", connection: "voice", detail });
  async function problem() {
    const { opener, dialog, text } = await renderDialog();
    await userEvent.click(opener);
    const kind = (name: string) =>
      userEvent.click(dialog.getByRole("radio", { name }));
    await kind("Problem");
    await userEvent.fill(text, "Das Bild ruckelt");
    const box = dialog.getByRole("checkbox", { name: "Diagnose mitschicken" });
    const send = () =>
      userEvent.click(dialog.getByRole("button", { name: "Senden" }));
    return { dialog, kind, box, send };
  }

  it("go along with a problem once ticked, exactly as shown", async () => {
    called();
    const { dialog, box, send } = await problem();
    await expect.element(box).not.toBeChecked();
    await userEvent.click(box);
    await expect
      .element(dialog.getByRole("term").filter({ hasText: "Diagnose" }))
      .toBeVisible();
    await userEvent.click(dialog.getByText("Inhalt ansehen"));
    called("screen");
    const shown = dialog.element().querySelector("pre")!;
    await expect.element(page.elementLocator(shown)).toBeVisible();
    await send();
    const { diagnostics } = sent();
    expect(diagnostics?.events.map((event) => event.detail)).toEqual([
      "camera",
    ]);
    expect(JSON.parse(shown.textContent)).toEqual(diagnostics);
  });

  it("stay out while unticked, and with another kind", async () => {
    called();
    const { box, kind, send } = await problem();
    await send();
    expect(sent().diagnostics).toBeNull();
    sending.mutate.mockReset();

    await userEvent.click(box);
    await kind("Idee");
    await expect.element(box).not.toBeInTheDocument();
    await send();
    expect(sent().diagnostics).toBeNull();
  });

  it("are not offered before a call, nor by a v0.24 server", async () => {
    const { box } = await problem();
    await expect.element(box).not.toBeInTheDocument();
    sending.diagnostics = false;
    called();
    closeFeedbackDialog();
    openFeedbackDialog();
    await expect
      .element(page.getByRole("radio", { name: "Problem" }))
      .toBeVisible();
    expect(box.query()).toBeNull();
  });
});

describe("feedback dialog, as read out", () => {
  async function opened() {
    const parts = await renderDialog();
    await userEvent.click(parts.opener);
    await expect.element(parts.dialog).toBeVisible();
    return parts;
  }

  it("is titled and described", async () => {
    const { dialog } = await opened();
    await expect
      .element(dialog)
      .toHaveAccessibleDescription(
        "Sag den Betreibern dieser Instanz, was dir auffällt.",
      );
  });

  it("offers the three kinds as one radio group, Idee chosen and the one Tab stop", async () => {
    const { dialog, text } = await opened();
    const group = dialog.getByRole("radiogroup", { name: "Worum geht es?" });
    const kinds = group
      .getByRole("radio")
      .elements()
      .map((chip) => [chip.textContent, chip.getAttribute("aria-checked")]);
    expect(kinds).toEqual([
      ["Idee", "true"],
      ["Problem", "false"],
      ["Lob", "false"],
    ]);
    // Back from the text field, Tab passes the group once, at the chosen kind.
    await userEvent.click(text);
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(document.activeElement).toBe(
      group.getByRole("radio", { name: "Idee" }).element(),
    );
  });

  it("asks for the text with the kind's placeholder and the limits", async () => {
    const { dialog, text } = await opened();
    await expect.element(text).toBeRequired();
    await expect.element(text).toHaveAttribute("maxlength", "4000");
    await expect
      .element(text)
      .toHaveAttribute("placeholder", "Was würdest du dir wünschen?");
    await userEvent.click(dialog.getByRole("radio", { name: "Problem" }));
    await expect
      .element(text)
      .toHaveAttribute(
        "placeholder",
        "Was ist passiert, und was hättest du erwartet?",
      );
    await userEvent.click(dialog.getByRole("radio", { name: "Lob" }));
    await expect
      .element(text)
      .toHaveAttribute("placeholder", "Was gefällt dir?");
  });

  it("counts down from 3,600 characters, announced under 100 left", async () => {
    updateFeedbackDraft({ text: "a".repeat(3599) });
    const { dialog, text } = await opened();
    const counter = dialog.getByText(/^Noch \d+ Zeichen$/);
    await expect.element(counter).not.toBeInTheDocument();

    updateFeedbackDraft({ text: "a".repeat(3600) });
    await expect.element(counter).toHaveTextContent("Noch 400 Zeichen");
    await expect.element(text).toHaveAccessibleDescription(/Noch 400 Zeichen/);
    await expect.element(counter).not.toHaveAttribute("aria-live");

    updateFeedbackDraft({ text: "a".repeat(3950) });
    await expect.element(counter).toHaveTextContent("Noch 50 Zeichen");
    await expect.element(counter).toHaveAttribute("aria-live", "polite");
  });

  it("shows exactly what is sent along", async () => {
    const { dialog, text } = await opened();
    const shown = (role: "term" | "definition") =>
      dialog
        .getByRole(role)
        .elements()
        .map((element) => element.textContent);
    const terms = shown("term");
    const values = shown("definition");
    await userEvent.fill(text, "Hallo");
    await userEvent.click(dialog.getByRole("button", { name: "Senden" }));
    const { context } = sent();

    expect(Object.keys(context).sort()).toEqual([
      "app_version",
      "client",
      "locale",
      "os",
      "page",
    ]);
    expect(context).toMatchObject({ client: "web", locale: "de" });
    expect(terms).toEqual(["App", "System", "Version", "Sprache", "Seite"]);
    expect(values).toEqual([
      "Web-App",
      context.os === "other" ? "Unbekannt" : OS_NAMES[context.os],
      context.app_version,
      "Deutsch",
      context.page,
    ]);
    await expect
      .element(
        dialog.getByText(
          "Sonst nichts: keine Protokolle, keine weiteren Daten.",
        ),
      )
      .toBeVisible();
  });
});
