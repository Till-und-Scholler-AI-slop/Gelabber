// A link to a conversation the viewer is not part of says so (GEL-310); one
// that went while it was theirs closes as before.
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "../api/client.ts";

const fixture = vi.hoisted(() => ({
  dm: {} as Record<string, unknown>,
  dms: {} as Record<string, unknown>,
}));

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useParams: () => ({ channelId: "d1" }),
  useNavigate: () => () => Promise.resolve(),
  Link: ({ children, to }: { children: ReactNode; to: string }) => (
    <a href={to}>{children}</a>
  ),
}));
vi.mock("@tanstack/react-query", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-query")>()),
  useQueryClient: () => ({}),
}));
vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  useUserId: () => "u1",
}));
vi.mock("../dms/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/queries.ts")>()),
  useDm: () => fixture.dm,
  useDms: () => fixture.dms,
  forgetDm: () => {},
  useReopenClosedDm: () => {},
}));

vi.mock("../discover/serverTag.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../discover/serverTag.ts")>()),
  useOwnServerTag: () => undefined,
}));
// The address of a call: useRingLink.browser.test.tsx.
vi.mock("../voice/useRingLink.ts", () => ({ useRingLink: () => {} }));
vi.mock("../components/TypingBar.tsx", () => ({ TypingBar: () => null }));
vi.mock("../components/UserProfileDialog.tsx", () => ({
  UserProfileDialog: () => null,
}));
vi.mock("../friends/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../friends/queries.ts")>()),
  useAcceptDmRequest: () => ({ mutate: () => {}, isPending: false }),
  useDeclineDmRequest: () => ({ mutate: () => {}, isPending: false }),
}));

// The pane is MessagePane's tests'; here, what the conversation hands it.
vi.mock("../components/MessagePane.tsx", () => ({
  MessagePane: (props: {
    title: ReactNode;
    composer?: ReactNode;
    footer?: ReactNode;
    canSend: boolean;
    canReact: boolean;
    readOnlyNote?: string;
    textOnly?: boolean;
  }) => (
    <div
      data-can-send={props.canSend}
      data-can-react={props.canReact}
      data-text-only={props.textOnly}
    >
      {props.title}
      {props.composer ??
        (props.canSend ? <textarea /> : <p>{props.readOnlyNote}</p>)}
      {props.footer}
    </div>
  ),
}));

import { DmChannelPage } from "./DmChannelPage.tsx";

const gone = {
  data: undefined,
  error: new ApiError("not_found", 404, "not_found"),
  isFetching: false,
  refetch: () => {},
};

beforeEach(() => {
  fixture.dm = gone;
});

describe("a conversation the API calls gone", () => {
  it("says there is no access when it never was the viewer's", () => {
    for (const dms of [
      { data: [], isError: false },
      { data: undefined, isError: true },
    ]) {
      fixture.dms = dms;
      const html = renderToStaticMarkup(<DmChannelPage />);
      expect(html).toContain("<h1>Kein Zugriff</h1>");
      expect(html).toContain(
        "Du hast keinen Zugriff auf diesen Kanal oder diese Unterhaltung.",
      );
      expect(html).not.toContain("not_found");
    }
  });

  it("waits for the list before it says so", () => {
    fixture.dms = { data: undefined, isError: false };
    expect(renderToStaticMarkup(<DmChannelPage />)).toBe("");
  });

  it("closes as before when it was in the list", () => {
    fixture.dms = {
      data: [
        {
          id: "d1",
          created_at: "2026-01-01T00:00:00Z",
          peer: { id: "u2", name: "Bea", avatar_url: null },
        },
      ],
      isError: false,
    };
    expect(renderToStaticMarkup(<DmChannelPage />)).toBe("");
  });
});

// GEL-291: a conversation with a deleted account stays readable and takes
// nothing new.
describe("a conversation whose peer deleted their account", () => {
  it("names them „Gelöschtes Konto“, opens no profile and has no composer", () => {
    const dm = {
      id: "d1",
      kind: "dm",
      created_at: "2026-01-01T00:00:00Z",
      peer: { id: "u2", name: "", avatar_url: null, deleted: true },
    };
    fixture.dm = {
      data: dm,
      error: null,
      isFetching: false,
      refetch: () => {},
    };
    fixture.dms = { data: [dm], isError: false };
    const html = renderToStaticMarkup(<DmChannelPage />);
    expect(html).toContain('data-can-send="false" data-can-react="false"');
    expect(html).toContain("<h1>Gelöschtes Konto</h1>");
    expect(html).not.toContain('aria-haspopup="dialog"');
    expect(html).toContain(
      "Dieses Konto wurde gelöscht. Du kannst die Unterhaltung weiter lesen, aber nichts mehr schreiben.",
    );
    expect(html).not.toContain("<textarea");
  });
});

// GEL-318: one's own request takes text alone, and after its last message
// the composer waits for the answer.
describe("one's own message request", () => {
  function render(remaining: number) {
    const dm = {
      id: "d1",
      kind: "dm",
      created_at: "2026-01-01T00:00:00Z",
      peer: { id: "u2", name: "Bea", avatar_url: null },
      request: { incoming: false, remaining },
    };
    fixture.dm = {
      data: dm,
      error: null,
      isFetching: false,
      refetch: () => {},
    };
    fixture.dms = { data: [dm], isError: false };
    return renderToStaticMarkup(<DmChannelPage />);
  }

  it("takes text alone and says how many messages are left", () => {
    const html = render(1);
    expect(html).toContain('data-can-send="true"');
    expect(html).toContain('data-text-only="true"');
    expect(html).toContain("<textarea");
    expect(html).toContain(
      "Bis Bea annimmt, geht noch 1 Nachricht, nur Text ohne Links.",
    );
  });

  it("waits for the answer after the last message", () => {
    const html = render(0);
    expect(html).toContain('data-can-send="false"');
    expect(html).not.toContain("<textarea");
    expect(html).toContain(
      "Nachrichtenanfrage: Warte, bis Bea annimmt. Mehr Nachrichten gehen erst danach.",
    );
    // Said once, in the composer's place.
    expect(html.split("Warte, bis Bea annimmt").length).toBe(2);
  });
});
