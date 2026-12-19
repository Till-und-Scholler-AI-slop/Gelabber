// What a draft's `:name:` and emoticons are sent as (GEL-344), in every
// field that sends message text.

import { useEffect, useEffectEvent, useMemo, useRef } from "react";

import { useCurrentLocale } from "../i18n/locale.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import {
  convertEmoji,
  mayHaveEmojiCode,
  useEmojiIndex,
} from "../messages/emojiCodes.ts";
import { emojiToken } from "../messages/serverEmoji.ts";
import type { ServerEmoji } from "../servers/types.ts";

/** Turns every `:name:` of `draft` into its emoji for sending, the own ones of
 * the server it goes to included. Not `ready` while the Unicode names are
 * still loading; when they do not load, those go as typed. */
export function useEmojiConversion(
  draft: string,
  serverEmoji: readonly ServerEmoji[],
): {
  ready: boolean;
  convert: (wire: string) => string;
} {
  const locale = useCurrentLocale();
  const emoticons = useInterfacePreferences((state) => state.emoticons);
  const own = useMemo(
    () =>
      new Map(serverEmoji.map((e) => [e.name.toLowerCase(), emojiToken(e)])),
    [serverEmoji],
  );
  const wanted = mayHaveEmojiCode(draft);
  const { index, failed } = useEmojiIndex(wanted);
  return {
    ready: !wanted || index !== null || failed,
    convert: (wire) =>
      convertEmoji(wire, index?.byName[locale], emoticons, own),
  };
}

/** `run` as it is now when `ready`, else as soon as it is, unless `draft`
 * has changed until then. */
export function useWhenReady(
  ready: boolean,
  draft: string,
  run: () => void,
): () => void {
  const held = useRef<string | null>(null);
  const release = useEffectEvent(() => {
    if (held.current === draft) run();
    held.current = null;
  });
  useEffect(() => {
    if (ready) release();
  }, [ready]);
  return () => {
    if (ready) run();
    else held.current = draft;
  };
}
