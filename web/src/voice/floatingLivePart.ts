// The floating view (GEL-147) is a chunk of its own, loaded with the voice
// room's tiles when it first shows.

import { translate } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { lazyPart } from "../components/lazyPart.tsx";

export const FloatingLivePart = lazyPart(
  () => import("./FloatingLive.tsx").then((module) => module.FloatingLive),
  () => translate(texts, "error.roomLoadFailed"),
);
