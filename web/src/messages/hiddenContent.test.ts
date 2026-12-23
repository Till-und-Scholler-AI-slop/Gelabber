import { describe, expect, it } from "vitest";

import type { ServerDetail } from "../servers/types.ts";
import { contentHidden } from "./hiddenContent.ts";
import type { ReadState } from "./readState.ts";

const row = (channel_id: string, content_hidden: boolean) =>
  ({ channel_id, server_id: "s1", content_hidden }) as ReadState;
const detail = (channel_notices: string[], more: Partial<ServerDetail> = {}) =>
  ({
    channels: ["filme", "hilfe"].map((id) => ({
      id,
      content_warning: channel_notices.includes(id) ? "spoiler" : null,
    })),
    channel_notices,
    ...more,
  }) as unknown as ServerDetail;

describe("whether a content warning still hides a channel (GEL-264)", () => {
  it.each([
    ["nothing known yet", undefined, undefined, true],
    ["its row says so", undefined, [row("filme", true)], true],
    ["its row does not", undefined, [row("filme", false)], false],
    [
      "the server, before its row",
      detail(["filme"]),
      [row("filme", false)],
      true,
    ],
    [
      "the server, without its row",
      detail(["filme"]),
      [row("hilfe", false)],
      true,
    ],
    ["the server has no warning for it", detail(["hilfe"]), [], false],
    ["only another row, hidden", undefined, [row("hilfe", true)], true],
    ["only another row, not hidden", undefined, [row("hilfe", false)], false],
    [
      "a kept server without a warning",
      detail([], { saved: true }),
      undefined,
      true,
    ],
  ])("%s", (_, server, rows, hidden) => {
    expect(contentHidden("s1", "filme", server, rows)).toBe(hidden);
  });
});
