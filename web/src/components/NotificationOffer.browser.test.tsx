import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";
import type { ReactNode } from "react";

import {
  askedKey,
  notificationsAsked,
  offerNotifications,
  resetNotificationOfferForTests,
  useNotificationOffer,
} from "../pwa/notificationOffer.ts";
import { refreshNotificationPermission } from "../pwa/permission.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { useVoice } from "../voice/voiceStore.ts";
import { MessageAlertSettings } from "./MessageAlertSettings.tsx";
import { NotificationOffer } from "./NotificationOffer.tsx";

// Outside a router: a link is its address (GEL-247).
vi.mock("@tanstack/react-router", () => ({
  Link: ({
    to,
    params,
    className,
    children,
  }: {
    to: string;
    params?: { area?: string };
    className?: string;
    children: ReactNode;
  }) => (
    <a href={to.replace("$area", params?.area ?? "")} className={className}>
      {children}
    </a>
  ),
}));
// No push service in a test browser.
vi.mock("../pwa/push.ts", () => ({ syncPush: async () => "off" }));
vi.mock("../auth/scope.ts", async (original) => ({
  ...(await original<typeof import("../auth/scope.ts")>()),
  useUserId: () => "ada",
}));

const ADA = "ada";

/** The browser: what it allows now, and what it answers when asked. */
function browser(permission: string, answer: string | Error = permission) {
  const api = {
    permission,
    requestPermission: vi.fn(async () => {
      if (answer instanceof Error) throw answer;
      api.permission = answer;
      return answer;
    }),
  };
  vi.stubGlobal("Notification", api);
  refreshNotificationPermission();
  return api;
}

const offer = () => page.getByRole("region", { name: "Benachrichtigungen" });
/** The card's sentence, exactly. */
const said = (text: string) => offer().getByText(text, { exact: true });
const accept = () => page.getByRole("button", { name: "Einschalten" });
const notNow = () => page.getByRole("button", { name: "Nicht jetzt" });
const enabled = () => useMediaSettings.getState().desktopNotify;

function forget() {
  localStorage.removeItem(askedKey(ADA));
  resetNotificationOfferForTests();
  useMediaSettings.getState().patch({ desktopNotify: false });
  useVoice.setState({ status: "idle" });
}

// GEL-201: the offer, from the message that raises it to its answer.
describe("the offer to turn notifications on", () => {
  beforeEach(forget);
  afterEach(() => {
    forget();
    vi.unstubAllGlobals();
    refreshNotificationPermission();
  });

  it("asks the browser from the click, turns the switch on and says so", async () => {
    const api = browser("default", "granted");
    await render(<NotificationOffer userId={ADA} />);
    expect(offer().query()).toBeNull();
    offerNotifications(ADA);
    await expect
      .element(
        said(
          "Soll Gelabber dir Bescheid geben, wenn der Tab im Hintergrund ist? Dein Browser fragt gleich um Erlaubnis.",
        ),
      )
      .toBeVisible();

    await userEvent.click(accept());
    // The card stays for a moment and says where to change it.
    await expect
      .element(
        said(
          "Benachrichtigungen sind an. Ändern kannst du das unter Einstellungen → Benachrichtigungen.",
        ),
      )
      .toBeVisible();
    expect(offer().element().querySelector("button")).toBeNull();
    // The focus stays in the card, not on the page behind it.
    expect(document.activeElement).toBe(offer().element());
    expect(api.requestPermission).toHaveBeenCalledOnce();
    expect(enabled()).toBe(true);
    expect(notificationsAsked(ADA)).toBe(true);
    await userEvent.keyboard("{Escape}");
    await expect.element(offer()).not.toBeInTheDocument();
  });

  it("says where to allow them when the browser blocks them, and ends", async () => {
    browser("default", "denied");
    await render(<NotificationOffer userId={ADA} />);
    offerNotifications(ADA);
    await userEvent.click(accept());
    await expect
      .element(
        said(
          "Dein Browser blockiert Benachrichtigungen. Wie du sie erlaubst, steht unter Einstellungen → Benachrichtigungen.",
        ),
      )
      .toBeVisible();
    expect(accept().query()).toBeNull();
    await userEvent.click(page.getByRole("button", { name: "Schließen" }));
    await expect.element(offer()).not.toBeInTheDocument();
    expect(enabled()).toBe(false);
    expect(notificationsAsked(ADA)).toBe(true);
  });

  it("stays where the browser prompt was only closed", async () => {
    browser("default", "default");
    await render(<NotificationOffer userId={ADA} />);
    offerNotifications(ADA);
    await userEvent.click(accept());
    await expect.element(accept()).toBeEnabled();
    await expect
      .element(
        said(
          "Soll Gelabber dir Bescheid geben, wenn der Tab im Hintergrund ist? Dein Browser fragt gleich um Erlaubnis.",
        ),
      )
      .toBeVisible();
    expect(notificationsAsked(ADA)).toBe(false);
  });

  it("does not promise a browser prompt where they are allowed already", async () => {
    browser("granted");
    await render(<NotificationOffer userId={ADA} />);
    offerNotifications(ADA);
    await expect
      .element(
        said(
          "Soll Gelabber dir Bescheid geben, wenn der Tab im Hintergrund ist?",
        ),
      )
      .toBeVisible();
    expect(offer().element().textContent).not.toContain("Dein Browser fragt");
  });

  it("waits while a call is joined and shows when it ends", async () => {
    browser("default");
    useVoice.setState({ status: "joined" });
    /** Renders with the card, once the page holds the offer. */
    function Held() {
      const held = useNotificationOffer((offer) => offer.userId === ADA);
      return held ? <p>gehalten</p> : null;
    }
    await render(
      <>
        <NotificationOffer userId={ADA} />
        <Held />
      </>,
    );
    offerNotifications(ADA);
    await expect.element(page.getByText("gehalten")).toBeVisible();
    expect(offer().query()).toBeNull();
    useVoice.setState({ status: "idle" });
    await expect.element(offer()).toBeVisible();
  });

  it("comes before the page in the tab order, and Esc puts it off", async () => {
    const api = browser("default", "granted");
    await render(
      <>
        <NotificationOffer userId={ADA} />
        <main>
          <button type="button">Kanal</button>
        </main>
      </>,
    );
    offerNotifications(ADA);
    await expect.element(offer()).toBeVisible();
    // Only the sentence is announced, not the buttons with it.
    expect(page.getByRole("status").element().textContent).toBe(
      "Soll Gelabber dir Bescheid geben, wenn der Tab im Hintergrund ist? Dein Browser fragt gleich um Erlaubnis.",
    );
    await userEvent.tab();
    expect(document.activeElement).toBe(notNow().element());
    await userEvent.keyboard("{Escape}");
    await expect.element(offer()).not.toBeInTheDocument();
    expect(api.requestPermission).not.toHaveBeenCalled();
    expect(notificationsAsked(ADA)).toBe(true);
  });

  it("goes with „Nicht jetzt“ for this page load, without asking the browser", async () => {
    const api = browser("default", "granted");
    await render(<NotificationOffer userId={ADA} />);
    offerNotifications(ADA);
    await userEvent.click(notNow());
    await expect.element(offer()).not.toBeInTheDocument();
    expect(api.requestPermission).not.toHaveBeenCalled();
    expect(enabled()).toBe(false);
    expect(notificationsAsked(ADA)).toBe(true);
    // The next message written to the account raises nothing in this page.
    offerNotifications(ADA);
    expect(offer().query()).toBeNull();
    // A later page load offers it once more.
    resetNotificationOfferForTests(Date.now() + 1);
    offerNotifications(ADA);
    await expect.element(offer()).toBeVisible();
  });

  // GEL-514: the browser's question may show where nobody looks; the
  // button says what it waits for.
  it("says that it waits for the browser while the browser asks", async () => {
    const api = browser("default");
    api.requestPermission.mockReturnValue(new Promise(() => {}));
    await render(<NotificationOffer userId={ADA} />);
    offerNotifications(ADA);
    await userEvent.click(accept());
    const waiting = page.getByRole("button", {
      name: "Warte auf den Browser…",
    });
    await expect.element(waiting).toHaveAttribute("aria-busy", "true");
    expect(accept().query()).toBeNull();
  });

  // GEL-514: it slides away instead of vanishing, keeping its words.
  it("leaves with an exit, saying what it said", async () => {
    browser("default");
    await render(<NotificationOffer userId={ADA} />);
    offerNotifications(ADA);
    await expect.element(offer()).toBeVisible();
    const card = offer().element();
    const text = card.textContent;
    await userEvent.click(notNow());
    expect(card.getAttribute("data-state")).toBe("closed");
    expect(card.hasAttribute("inert")).toBe(true);
    expect(card.textContent).toBe(text);
    await vi.waitFor(() => expect(card.isConnected).toBe(false));
  });

  it("stays and says so where the browser could not ask", async () => {
    browser("default", new TypeError("no prompt here"));
    await render(<NotificationOffer userId={ADA} />);
    offerNotifications(ADA);
    await userEvent.click(accept());
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent(
        "Die Berechtigung konnte nicht abgefragt werden. Versuche es erneut.",
      );
    await expect.element(offer()).toBeVisible();
    await expect.element(accept()).toBeEnabled();
    expect(enabled()).toBe(false);
    expect(notificationsAsked(ADA)).toBe(false);
  });

  it("goes when another tab of the browser answered it, not for another account's answer", async () => {
    browser("default");
    await render(<NotificationOffer userId={ADA} />);
    offerNotifications(ADA);
    await expect.element(offer()).toBeVisible();
    // What the browser tells the other tabs of a `localStorage` write.
    const told = (key: string, newValue = "1") =>
      window.dispatchEvent(new StorageEvent("storage", { key, newValue }));
    told(askedKey("bob"));
    await expect.element(offer()).toBeVisible();
    // „Nicht jetzt“ there puts it off here too.
    told(askedKey(ADA), `later:${Date.now()}`);
    await expect.element(offer()).not.toBeInTheDocument();
  });

  it("goes when the switch in the settings is set by hand", async () => {
    browser("default", "granted");
    await render(
      <>
        <NotificationOffer userId={ADA} />
        <MessageAlertSettings />
      </>,
    );
    offerNotifications(ADA);
    await expect.element(offer()).toBeVisible();
    await userEvent.click(
      page.getByRole("switch", {
        name: "Browser-Benachrichtigung, wenn der Tab nicht im Vordergrund ist",
      }),
    );
    await expect.element(offer()).not.toBeInTheDocument();
    expect(enabled()).toBe(true);
    expect(notificationsAsked(ADA)).toBe(true);
  });
});
