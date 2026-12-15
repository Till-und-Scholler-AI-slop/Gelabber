import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

// What the server answered about GIFs: nothing yet, on or off.
const gifs = vi.hoisted(() => ({
  status: undefined as { enabled: boolean } | undefined,
}));
vi.mock("../gifs/queries.ts", () => ({
  useGifStatus: () => ({ data: gifs.status }),
}));

import { Composer } from "./Composer.tsx";

beforeEach(() => {
  gifs.status = undefined;
});

// Enter in a field submits the form around it: a picker's search inside the
// composer form would send the half-written draft.
function markup(props: {
  channelName: string;
  mention: "#" | "";
  voice?: boolean;
}) {
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <Composer
        handle={null}
        channelId="c1"
        canSend
        canSendFiles
        author={{ id: "u1", name: "Ada", avatar_url: null }}
        attempts={[]}
        onSent={() => {}}
        onShowAttempt={() => {}}
        {...props}
      />
    </QueryClientProvider>,
  );
}

describe("composer", () => {
  // GEL-92: a channel that lets only some roles write says who does.
  it("shows why the user does not write here in place of the field", () => {
    const readOnly = (readOnlyNote?: string) =>
      renderToStaticMarkup(
        <QueryClientProvider client={new QueryClient()}>
          <Composer
            handle={null}
            channelId="c1"
            channelName="allgemein"
            canSend={false}
            readOnlyNote={readOnlyNote}
            canSendFiles
            mention="#"
            author={{ id: "u1", name: "Ada", avatar_url: null }}
            attempts={[]}
            onSent={() => {}}
            onShowAttempt={() => {}}
          />
        </QueryClientProvider>,
      );
    const limited = readOnly("Nur Moderation können hier schreiben.");
    expect(limited).toContain("Nur Moderation können hier schreiben.");
    expect(limited).not.toContain("<textarea");
    expect(readOnly()).toContain("Du kannst in diesem Kanal nicht schreiben.");
  });

  // GEL-110: a role preview shows the field the role would write in, and
  // sends nothing from it.
  it("shows the field disabled over the note in a role preview", () => {
    const html = renderToStaticMarkup(
      <QueryClientProvider client={new QueryClient()}>
        <Composer
          handle={null}
          channelId="c1"
          channelName="allgemein"
          canSend={false}
          readOnlyNote="Vorschau: Hier wird nichts gesendet."
          preview
          canSendFiles={false}
          mention="#"
          author={{ id: "u1", name: "Ada", avatar_url: null }}
          attempts={[]}
          onSent={() => {}}
          onShowAttempt={() => {}}
        />
      </QueryClientProvider>,
    );
    expect(html).toMatch(/<textarea[^>]*disabled/);
    expect(html).toContain('placeholder="Nachricht an #allgemein"');
    expect(html).toContain("Vorschau: Hier wird nichts gesendet.");
    expect(html).not.toContain("<form");
    expect(html).not.toContain('type="submit"');
  });

  it("keeps its picker dialogs outside the form", () => {
    const client = new QueryClient();
    const html = renderToStaticMarkup(
      <QueryClientProvider client={client}>
        <Composer
          handle={null}
          channelId="c1"
          channelName="allgemein"
          canSend
          canSendFiles
          mention="#"
          author={{ id: "u1", name: "Ada", avatar_url: null }}
          attempts={[]}
          onSent={() => {}}
          onShowAttempt={() => {}}
        />
      </QueryClientProvider>,
    );
    const form = html.slice(html.indexOf("<form"), html.indexOf("</form>"));
    expect(html).toContain("<form");
    expect(html).toContain("<dialog");
    expect(form).not.toContain("<dialog");
  });

  // GEL-512: "Nachricht an <name>" did not fit the voice chat's column.
  it("shows only “Nachricht” in a voice chat and names the channel in its label", () => {
    const html = markup({ channelName: "Lobby", mention: "", voice: true });
    expect(html).toContain('placeholder="Nachricht"');
    expect(html).toMatch(/<label[^>]*>Nachricht an Lobby<\/label>/);
  });

  // GEL-219: a switched-off GIF button says why instead of vanishing.
  it("shows the GIF button off, with the reason, where the instance switched GIFs off", () => {
    const button = (html: string) =>
      html.match(/<button[^>]*aria-label="GIF senden"[^>]*>/)?.[0];
    expect(button(markup({ channelName: "allgemein", mention: "#" }))).toBe(
      undefined,
    );
    gifs.status = { enabled: false };
    const off = button(markup({ channelName: "allgemein", mention: "#" }));
    expect(off).toContain(
      'title="GIFs sind auf dieser Instanz ausgeschaltet."',
    );
    expect(off).toContain('aria-disabled="true"');
    expect(off).toContain(
      'aria-description="GIFs sind auf dieser Instanz ausgeschaltet."',
    );
    expect(off).not.toContain(" disabled=");
    gifs.status = { enabled: true };
    const on = button(markup({ channelName: "allgemein", mention: "#" }));
    expect(on).toContain('title="GIF senden"');
    expect(on).not.toContain("aria-disabled");
  });

  it("names the channel in a text channel's field", () => {
    const html = markup({ channelName: "allgemein", mention: "#" });
    expect(html).toContain('placeholder="Nachricht an #allgemein"');
  });
});
