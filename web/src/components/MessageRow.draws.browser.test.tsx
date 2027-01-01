// How often a message's row is drawn as it appears (GEL-1036).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Profiler } from "react";
import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";
import { beforeEach, expect, it, onTestFinished, vi } from "vitest";

import { signIn } from "../auth/session.testing.ts";
import type { Message } from "../messages/types.ts";
import { MentionContext } from "./mentionContext.ts";
import { MessageRow } from "./MessageRow.tsx";

beforeEach(() => signIn("me", "Ada"));

const text = (content: string): Partial<Message> => ({ content });
const rows: Record<string, Partial<Message>> = {
  "a line of text": text("Treffen wir uns um acht?"),
  "a relative time": text("Bis <t:1798000000:R>!"),
  "a spoiler": text("Der Täter ist ||der Gärtner||."),
  "a link and an emoji": text("🎉 https://example.org/seite"),
  code: text('```js\nconst a = "b";\n```'),
  "a long message": text("Zeile für Zeile.\n".repeat(80)),
  "a mention": text("Hallo <@me>"),
  reactions: { reactions: [{ emoji: "👍", user_ids: ["bob", "me"] }] },
  "a picture": {
    attachments: [
      {
        id: "p1",
        filename: "bild.png",
        content_type: "image/png",
        size: 1000,
        width: 400,
        height: 300,
      },
    ],
  },
};

it.each(Object.entries(rows))("%s is drawn once", (_, given) => {
  const message: Message = {
    id: "m1",
    channel_id: "c1",
    author: { id: "bob", name: "Bob", avatar_url: null },
    content: "",
    created_at: "2026-12-19T10:00:00Z",
    edited_at: null,
    attachments: [],
    reactions: [],
    mentions: [],
    mention_everyone: false,
    ...given,
  };
  const members = [
    { id: "me", name: "Ada" },
    { id: "bob", name: "Bob" },
  ];
  const drawn = vi.fn();
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  onTestFinished(() => {
    root.unmount();
    host.remove();
  });
  flushSync(() =>
    root.render(
      <QueryClientProvider client={new QueryClient()}>
        <MentionContext.Provider
          value={{
            members,
            mentionable: members,
            roles: [],
            channels: [],
            me: "me",
            keywords: false,
          }}
        >
          <Profiler id="row" onRender={(_, phase) => drawn(phase)}>
            <MessageRow
              message={message}
              continued={false}
              mine={false}
              canSend
              canReact
              canDelete={false}
              onEdit={() => {}}
              onDelete={() => {}}
            />
          </Profiler>
        </MentionContext.Provider>
      </QueryClientProvider>,
    ),
  );
  // With what its layout effects asked for before anything was painted.
  expect(drawn.mock.calls.flat()).toEqual(["mount"]);
  expect(
    host.querySelector('[role="article"] [aria-haspopup="dialog"]'),
  ).not.toBeNull();
});
