import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { Composer } from "./Composer.tsx";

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

  it("names the channel in a text channel's field", () => {
    const html = markup({ channelName: "allgemein", mention: "#" });
    expect(html).toContain('placeholder="Nachricht an #allgemein"');
  });
});
