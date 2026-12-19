// What a draft's `:name:` and emoticons are sent as (GEL-344), in every
// field that sends message text.

import { useEffect, useEffectEvent, useRef } from "react";

import { useCurrentLocale } from "../i18n/locale.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import {
  convertEmoji,
  mayHaveEmojiCode,
  useEmojiIndex,
} from "../messages/emojiCodes.ts";

/** Converts what `draft` is sent as. Not `ready` while the names that tell
 * a `:name:` in it are still loading; when they do not load it goes as
 * typed. */
export function useEmojiConversion(draft: string): {
  ready: boolean;
  convert: (wire: string) => string;
} {
  const locale = useCurrentLocale();
  const emoticons = useInterfacePreferences((state) => state.emoticons);
  const wanted = mayHaveEmojiCode(draft);
  const { index, failed } = useEmojiIndex(wanted);
  return {
    ready: !wanted || index !== null || failed,
    convert: (wire) => convertEmoji(wire, index?.byName[locale], emoticons),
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
