// The search of a conversation's or a forum's header: what its field holds,
// where it looks, and the keys and requests that open it.
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";

import type { MentionMember } from "../messages/mentions.ts";
import type { WideSearch } from "../messages/MessageSearch.tsx";
import { looksFor, readSearch } from "../messages/searchFilters.ts";
import {
  clearSearchRequest,
  peekSearchRequest,
  useSearchRequest,
} from "../messages/searchRequest.ts";
import {
  rememberSearchesWide,
  useSearchesWide,
} from "../messages/searchScope.ts";
import { searchKey } from "./shellShortcuts.ts";

export function usePaneSearch({
  channelId,
  scope: searchScope,
  wide,
  members,
  open,
  onOpen,
}: {
  channelId: string;
  /** The look-up, which has the field, is open. */
  open: boolean;
  /** Opens it: a key or another place asked for the search. */
  onOpen: () => void;
  /** The conversation and the account: a change of either starts anew. */
  scope: string;
  wide: WideSearch | undefined;
  members: readonly MentionMember[];
}) {
  // What the header's search field holds, per channel and account; the
  // list shows its hits as soon as typing pauses (#377).
  const [search, setSearch] = useState<{ scope: string; text: string }>(() => ({
    scope: searchScope,
    text: peekSearchRequest(channelId) ?? "",
  }));
  const text = search.scope === searchScope ? search.text : "";
  const setText = useCallback(
    (text: string) => setSearch({ scope: searchScope, text }),
    [searchScope],
  );
  const [askedWide, setAskedWide] = useState<boolean | null>(() =>
    peekSearchRequest(channelId) === null ? null : true,
  );
  const rememberedWide = useSearchesWide();
  const searchesWide = wide !== undefined && (askedWide ?? rememberedWide);
  const [typed, setTyped] = useState(search);
  useEffect(() => {
    const timer = setTimeout(() => setTyped(search), 250);
    return () => clearTimeout(timer);
  }, [search]);
  const searched = text.trim() && typed.scope === searchScope ? typed.text : "";
  // The same people in either scope: changing it keeps the filters.
  const people = wide?.members ?? members;
  const field = useRef<HTMLInputElement>(null);
  const [wanted, setWanted] = useState(0);
  const write = useCallback(
    (text: string) => {
      setText(text);
      field.current?.focus();
    },
    [setText],
  );
  // Only a modal dialog blocks it: the desktop drawers are dialogs that
  // stay open.
  const searchByKey = useEffectEvent((event: globalThis.KeyboardEvent) => {
    const input = field.current;
    const asked = searchKey(event, {
      modal: document.querySelector("dialog:modal") !== null,
      inSearch:
        document.activeElement !== input
          ? null
          : searchesWide
            ? "wide"
            : "conversation",
    });
    if (!asked) return;
    event.preventDefault();
    if (!open) onOpen();
    setAskedWide(asked === "wide");
    setWanted((n) => n + 1);
  });
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => searchByKey(event);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  // The field takes the focus once the look-up shows it.
  useEffect(() => {
    if (wanted === 0 || !open) return;
    field.current?.focus({ preventScroll: true });
    field.current?.select();
  }, [wanted, open]);
  // A search asked for elsewhere (GEL-144): the pane opened with it, or is
  // open already. The focus follows once the dialog or menu it was asked
  // from has closed.
  const [taken, setTaken] = useState(() =>
    peekSearchRequest(channelId) === null ? 0 : 1,
  );
  const openForRequest = useEffectEvent(onOpen);
  useEffect(() => {
    if (taken === 0) return;
    clearSearchRequest(channelId);
    openForRequest();
    const frame = requestAnimationFrame(() =>
      field.current?.focus({ preventScroll: true }),
    );
    return () => cancelAnimationFrame(frame);
  }, [channelId, taken]);
  const take = useEffectEvent(() => {
    const text = peekSearchRequest(channelId);
    if (text === null) return;
    setText(text);
    setAskedWide(true);
    setTaken((n) => n + 1);
  });
  useEffect(() => useSearchRequest.subscribe(() => take()), []);
  return {
    field,
    text,
    setText,
    /** Searches for the text without waiting for a pause: Enter. */
    searchNow: () => setTyped(search),
    /** The text once typing paused, or Enter was pressed. */
    searched,
    searching: looksFor(readSearch(searched, people)),
    searchesWide,
    people,
    onScope: (wide: boolean) => {
      setAskedWide(null);
      rememberSearchesWide(wide);
    },
    onLeaveEmpty: () => {
      if (!text) setAskedWide(null);
    },
    /** Puts the caret into the field of a look-up opened anew. */
    focus: () => {
      setAskedWide(null);
      setWanted((n) => n + 1);
    },
    write,
  };
}
