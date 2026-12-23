// The whiteboard is a chunk of its own, shown through this part.

import { lazyPart } from "../components/lazyPart.tsx";
import { translate } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";

export const WhiteboardPart = lazyPart(
  () => import("./Whiteboard.tsx").then((module) => module.Whiteboard),
  () => translate(servers, "whiteboard.loadFailed"),
);
