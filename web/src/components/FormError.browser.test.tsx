import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const clipboard = vi.hoisted(() => ({
  copyText: vi.fn<(text: string) => Promise<boolean>>(async () => true),
}));
vi.mock("../servers/clipboard.ts", () => clipboard);

import { useEffect } from "react";

import { ApiError } from "../api/client.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { FormError } from "./FormError.tsx";

beforeEach(() => clipboard.copyText.mockClear());
afterEach(() => document.body.replaceChildren());

/** A form that failed with `error`, as the forms draw it. */
function Failed({ error }: { error: unknown }) {
  const { errors, fromError } = useFormErrors();
  useEffect(() => fromError(error), [error, fromError]);
  return <FormError message={errors.form} reference={errors.reference} />;
}

describe("a form's error line (GEL-216)", () => {
  it("offers to copy a server fault's reference", async () => {
    await render(
      <Failed
        error={
          new ApiError("internal", 500, "…", {}, null, {
            request_id: "0123456789abcdef",
          })
        }
      />,
    );
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent(
        "Auf dem Server ist etwas schiefgelaufen. Referenz: 0123456789abcdef",
      );
    await userEvent.click(
      page.getByRole("button", { name: "Referenz kopieren" }),
    );
    expect(clipboard.copyText).toHaveBeenCalledExactlyOnceWith(
      "0123456789abcdef",
    );
  });

  it("has no copy button without a reference to show", async () => {
    await render(
      <>
        <Failed error={new ApiError("internal", 500, "…")} />
        <Failed
          error={
            new ApiError("upstream_unavailable", 502, "…", {}, null, {
              request_id: "0123456789abcdef",
            })
          }
        />
      </>,
    );
    await expect.element(page.getByRole("alert").first()).toBeVisible();
    expect(page.getByRole("button").elements()).toHaveLength(0);
  });
});
