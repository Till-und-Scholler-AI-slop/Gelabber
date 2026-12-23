import { expect, it } from "vitest";

import { contentNotice } from "../servers/contentWarning.ts";
import type { ServerDetail } from "../servers/types.ts";
import { savedDetail } from "./rows.ts";

// GEL-264: the messages kept of a marked channel stay behind its notice.
it("keeps the content notices the person has not confirmed", () => {
  const detail = {
    id: "s1",
    adult: false,
    adult_notice: false,
    channels: [
      { id: "krimi", content_warning: "spoiler" },
      { id: "allgemein" },
    ],
    channel_notices: ["krimi"],
    members: [],
  } as unknown as ServerDetail;
  const kept = savedDetail(detail, new Map(), "ada");
  expect(contentNotice(kept, "krimi")).toMatchObject({ warning: "spoiler" });
  expect(contentNotice(kept, "allgemein")).toBeNull();
  const adult = { ...detail, adult: true, adult_notice: true };
  expect(contentNotice(savedDetail(adult, new Map(), "ada"))).toMatchObject({
    of: "server",
  });
});
