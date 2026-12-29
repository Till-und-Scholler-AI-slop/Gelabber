import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, onTestFinished, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// GEL-266: approving a new device in Sicherheit with the code it shows.

const api = vi.hoisted(() => ({ lookup: vi.fn(), approve: vi.fn() }));
vi.mock("../auth/deviceSignIn.ts", async (original) => ({
  ...(await original<typeof import("../auth/deviceSignIn.ts")>()),
  lookupDevice: api.lookup,
  approveDevice: api.approve,
}));

import { ApiError } from "../api/client.ts";
import type { WaitingDevice } from "../auth/deviceSignIn.ts";
import { SignInDeviceRow } from "./ApproveDevice.tsx";

const FIREFOX: WaitingDevice = {
  client: "firefox",
  os: "windows",
  version: "133",
  created_at: new Date().toISOString(),
  two_factor: false,
  passkey: false,
};

const refused = (fields: Record<string, string>) =>
  new ApiError("validation_failed", 422, "invalid", fields as never);

async function security() {
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <ul>
        <SignInDeviceRow userId="u1" />
      </ul>
    </QueryClientProvider>,
  );
}

const dialog = () => page.getByRole("dialog", { name: "Gerät anmelden" });

async function enter(code: string) {
  await userEvent.click(page.getByRole("button", { name: "Gerät anmelden" }));
  await userEvent.fill(dialog().getByLabelText("Code", { exact: true }), code);
  await userEvent.click(dialog().getByRole("button", { name: "Weiter" }));
}

beforeEach(() => {
  api.lookup.mockReset();
  api.approve.mockReset();
  api.approve.mockResolvedValue(undefined);
});

afterEach(() => {
  window.history.replaceState(null, "", window.location.pathname);
});

it("signs in a device by the code it shows, typed in any case", async () => {
  api.lookup.mockResolvedValue(FIREFOX);
  await security();
  await enter("abcd 2345");

  await expect
    .element(dialog().getByText("Firefox 133 unter Windows, gerade eben"))
    .toBeVisible();
  await expect
    .element(dialog().getByText("Dieses Gerät anmelden?"))
    .toBeVisible();
  await expect
    .element(
      dialog().getByText(
        "Melde nur Geräte an, die du gerade selbst benutzt. Gib nie einen Code ein, den dir jemand geschickt hat.",
      ),
    )
    .toBeVisible();
  expect(api.lookup).toHaveBeenCalledWith("ABCD2345");
  expect(api.approve).not.toHaveBeenCalled();

  await userEvent.click(dialog().getByRole("button", { name: "Anmelden" }));
  await expect
    .element(dialog().getByText("Das Gerät ist angemeldet."))
    .toBeVisible();
  expect(api.approve).toHaveBeenCalledWith("ABCD2345", { kind: "none" });
});

it("asks for the authenticator's code while two-factor sign-in is on", async () => {
  api.lookup.mockResolvedValue({ ...FIREFOX, two_factor: true });
  api.approve.mockRejectedValueOnce(refused({ code: "wrong" }));
  await security();
  await enter("ABCD-2345");
  const code = dialog().getByLabelText("Code aus der Authenticator-App");
  await expect.element(code).toBeVisible();

  // Nothing typed: nothing sent.
  await userEvent.click(dialog().getByRole("button", { name: "Anmelden" }));
  await expect.element(code).toHaveAttribute("aria-invalid", "true");
  expect(api.approve).not.toHaveBeenCalled();

  await userEvent.fill(code, "111111");
  await userEvent.click(dialog().getByRole("button", { name: "Anmelden" }));
  await expect
    .element(dialog().getByText("Der Code stimmt nicht."))
    .toBeVisible();

  await userEvent.fill(code, "123456");
  await userEvent.click(dialog().getByRole("button", { name: "Anmelden" }));
  await expect
    .element(dialog().getByText("Das Gerät ist angemeldet."))
    .toBeVisible();
  expect(api.approve).toHaveBeenLastCalledWith("ABCD2345", {
    kind: "code",
    code: "123456",
  });
});

it("says when a code is wrong or expired, and how long to wait after too many", async () => {
  api.lookup
    .mockRejectedValueOnce(refused({ device_code: "wrong" }))
    .mockRejectedValueOnce(
      new ApiError("rate_limited", 429, "too many", {}, 900),
    );
  await security();
  await enter("ABCD-2345");
  await expect
    .element(
      dialog().getByText(
        "Diesen Code gibt es nicht oder er ist abgelaufen. Sieh auf dem anderen Gerät nach.",
      ),
    )
    .toBeVisible();

  await userEvent.click(dialog().getByRole("button", { name: "Weiter" }));
  await expect
    .element(dialog().getByRole("alert"))
    .toHaveTextContent("Zu viele Versuche. Bitte 15 Minuten warten.");
});

it("checks what was typed before asking", async () => {
  await security();
  await enter("ABCD-0000");
  await expect
    .element(
      dialog().getByText("Gib die 8 Zeichen ein, die das andere Gerät zeigt."),
    )
    .toBeVisible();
  expect(api.lookup).not.toHaveBeenCalled();
});

it("goes back to the code when it expired before the approval", async () => {
  api.lookup.mockResolvedValue(FIREFOX);
  api.approve.mockRejectedValueOnce(refused({ device_code: "wrong" }));
  await security();
  await enter("ABCD-2345");
  await userEvent.click(dialog().getByRole("button", { name: "Anmelden" }));
  const field = dialog().getByLabelText("Code", { exact: true });
  await expect.element(field).toHaveAttribute("aria-invalid", "true");
  await expect.element(field).toHaveValue("ABCD-2345");
});

it("leaves the camera off when a typed code comes back", async () => {
  vi.stubGlobal(
    "BarcodeDetector",
    class {
      detect = async () => [];
    },
  );
  const camera = vi
    .spyOn(navigator.mediaDevices, "getUserMedia")
    .mockImplementation(async () => new MediaStream());
  onTestFinished(() => {
    vi.unstubAllGlobals();
    camera.mockRestore();
  });
  api.lookup.mockResolvedValue(FIREFOX);
  api.approve.mockRejectedValueOnce(refused({ device_code: "wrong" }));
  await security();
  await userEvent.click(page.getByRole("button", { name: "Gerät anmelden" }));
  await userEvent.click(
    dialog().getByRole("button", { name: "Mit der Kamera scannen" }),
  );
  expect(camera).toHaveBeenCalledOnce();
  const field = dialog().getByLabelText("Code", { exact: true });
  await userEvent.fill(field, "ABCD-2345");
  await userEvent.click(dialog().getByRole("button", { name: "Weiter" }));
  await userEvent.click(dialog().getByRole("button", { name: "Anmelden" }));
  await expect.element(field).toHaveAttribute("aria-invalid", "true");
  await expect
    .element(dialog().getByRole("button", { name: "Mit der Kamera scannen" }))
    .toBeVisible();
  expect(camera).toHaveBeenCalledOnce();
});

// The QR code leads to /approve-device#CODE, which opens Sicherheit so.
it("opens with the device of a scanned QR code, and drops the code from the address", async () => {
  window.history.replaceState(null, "", "#device=ABCD2345");
  api.lookup.mockResolvedValue(FIREFOX);
  await security();
  await expect
    .element(dialog().getByText("Dieses Gerät anmelden?"))
    .toBeVisible();
  expect(api.lookup).toHaveBeenCalledWith("ABCD2345");
  expect(window.location.hash).toBe("");
});
