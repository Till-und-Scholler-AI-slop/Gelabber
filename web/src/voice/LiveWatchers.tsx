// Who watches a Live (#521): the count on its caption and the list it
// opens, which the own Live's menu shows too. Everyone else in the channel
// is listed apart.

import { useEffect, useRef, useState, type RefObject } from "react";

import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { formatNumber } from "../i18n/format.ts";
import type { Member } from "../servers/types.ts";
import { Avatar } from "../components/Avatar.tsx";
import { EyeIcon } from "../components/Icons.tsx";
import { Popover, type PopoverPlacement } from "../components/ui/Popover.tsx";
import {
  useLiveWatchers,
  watchersTitle,
  type LiveWatcherList,
  type WatchPerson,
} from "./useLiveWatchers.ts";

function LiveWatchersPopover({
  open,
  onClose,
  anchor,
  placement,
  list,
}: {
  open: boolean;
  onClose: () => void;
  anchor: RefObject<HTMLElement | null>;
  placement: PopoverPlacement;
  list: LiveWatcherList;
}) {
  const t = useT(voice);
  const title = watchersTitle(t, list.watching.length);
  return (
    <Popover
      open={open}
      onClose={onClose}
      anchor={anchor}
      label={title}
      placement={placement}
      className="voice-watchers"
    >
      <strong className="voice-watchers-head">{title}</strong>
      <WatcherLists list={list} />
    </Popover>
  );
}

/** Who watches, then who in the channel does not. */
export function WatcherLists({ list }: { list: LiveWatcherList }) {
  const t = useT(voice);
  return (
    <>
      {list.watching.length > 0 ? <People people={list.watching} /> : null}
      {list.notWatching.length > 0 ? (
        <section className="voice-watchers-others">
          <h3>{t("watchers.notWatching")}</h3>
          <People people={list.notWatching} />
        </section>
      ) : null}
    </>
  );
}

function People({ people }: { people: WatchPerson[] }) {
  return (
    <ul className="voice-watchers-people">
      {people.map((person) => (
        <li key={person.id}>
          <Avatar
            id={person.id}
            name={person.name}
            url={person.url}
            decorative
          />
          <span>{person.label}</span>
        </li>
      ))}
    </ul>
  );
}

/** The eye and the count on a Live's caption; a press lists the watchers. */
export function LiveWatchCount({
  serverId,
  channelId,
  owner,
  members,
}: {
  serverId: string;
  channelId: string;
  owner: string;
  members: readonly Member[] | undefined;
}) {
  const t = useT(voice);
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const list = useLiveWatchers({ serverId, channelId, owner, members });
  const count = list.watching.length;
  // A Live that ends with its list open takes the tile, the list and the
  // way back with it: focus goes to the page instead of nowhere.
  useEffect(() => {
    if (!open) return;
    const button = anchor.current;
    return () => {
      if (button?.isConnected || document.activeElement !== document.body)
        return;
      document
        .getElementById("workspace-content")
        ?.focus({ preventScroll: true });
    };
  }, [open]);
  return (
    <>
      <button
        ref={anchor}
        type="button"
        className="voice-live-count"
        aria-label={
          count === 0
            ? t("watchers.countLabelNone")
            : t("watchers.countLabel", { count })
        }
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      >
        <EyeIcon size={14} />
        <span>{formatNumber(count)}</span>
      </button>
      <LiveWatchersPopover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        placement="top-start"
        list={list}
      />
    </>
  );
}
