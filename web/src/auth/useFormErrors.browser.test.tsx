import { useRef, useState } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import { useFormErrors } from "./useFormErrors.ts";

afterEach(() => vi.restoreAllMocks());

const refused = () =>
  new ApiError("validation_failed", 422, "refused", {
    name: "reserved",
    email: "taken",
  });

/** Refuses two fields when sent; `answer` ends the sending. */
function Form({ answer }: { answer: Promise<void> }) {
  const form = useRef<HTMLFormElement>(null);
  const { errors, fromError } = useFormErrors(form);
  const [sending, setSending] = useState(false);
  return (
    <form
      ref={form}
      onSubmit={(event) => {
        event.preventDefault();
        setSending(true);
        void answer.then(() => setSending(false));
        fromError(refused());
      }}
    >
      {["note", "name", "email"].map((field) => (
        <input
          key={field}
          aria-label={field}
          aria-invalid={field in errors.fields}
          disabled={sending}
        />
      ))}
      <button>Speichern</button>
    </form>
  );
}
const save = () => page.getByRole("button", { name: "Speichern" }).click();
const field = (name: string) => page.getByRole("textbox", { name });

it("focuses the first refused field, however late the page shows it as refused", async () => {
  // A slow device: the next frame comes before React has rendered.
  vi.spyOn(window, "requestAnimationFrame").mockImplementation((frame) => {
    frame(performance.now());
    return 0;
  });
  await render(<Form answer={Promise.resolve()} />);
  await save();
  await expect.element(field("name")).toHaveFocus();
});

it("focuses the refused field once it can be edited again", async () => {
  const answer = Promise.withResolvers<void>();
  await render(<Form answer={answer.promise} />);
  await save();
  await expect.element(field("name")).toHaveAttribute("aria-invalid", "true");
  await expect.element(field("name")).toBeDisabled();
  await new Promise((frame) => requestAnimationFrame(frame));
  answer.resolve();
  await expect.element(field("name")).toHaveFocus();
});
