// The operator's notice (GEL-308) as a card in the notices under the top
// bar (topNotices.css): a title, the text in the viewer's language and a
// close button. A closed notice stays closed in this browser until an
// operator publishes another one.

import { useEffect, useState } from "react";

import { CloseIcon } from "../components/Icons.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import {
  CLOSED_NOTICE_KEY,
  closeNotice,
  closedNotice,
  noticeText,
  noticeTitle,
  type Notice,
} from "./notice.ts";
import { useNotice } from "./queries.ts";
import "./notice.css";

/** setTimeout's longest wait; a later end is met by a later fetch. */
const LONGEST_WAIT_MS = 2 ** 31 - 1;

/** The id of the shown notice once its end has passed. */
function useEnded(notice: Notice | null): string | null {
  const [ended, setEnded] = useState<string | null>(null);
  const id = notice?.id;
  const endsAt = notice?.ends_at ?? null;
  useEffect(() => {
    if (id === undefined || endsAt === null) return;
    const wait = Math.max(0, Date.parse(endsAt) - Date.now());
    if (wait > LONGEST_WAIT_MS) return;
    const timer = setTimeout(() => setEnded(id), wait);
    return () => clearTimeout(timer);
  }, [id, endsAt]);
  return ended;
}

/** The notice closed last, here or in another tab of this browser. */
function useClosed(): [string | null, (id: string) => void] {
  const [closed, setClosed] = useState(closedNotice);
  useEffect(() => {
    const changed = (event: StorageEvent) => {
      if (event.key === CLOSED_NOTICE_KEY) setClosed(event.newValue);
    };
    window.addEventListener("storage", changed);
    return () => window.removeEventListener("storage", changed);
  }, []);
  const close = (id: string) => {
    closeNotice(id);
    setClosed(id);
  };
  return [closed, close];
}

export function NoticeBanner() {
  const t = useT(shell);
  // Read for the text, and so the title follows a change of language.
  const locale = useCurrentLocale();
  const notice = useNotice().data ?? null;
  const [closed, close] = useClosed();
  const ended = useEnded(notice);
  const shown =
    notice !== null && notice.id !== closed && notice.id !== ended
      ? notice
      : null;
  const title = shown ? noticeTitle(shown) : null;
  return (
    <>
      {/* Only the title is announced, not the button with it. */}
      <p role="status" className="gel-notice__announce">
        {title}
      </p>
      {shown ? (
        <section
          className={`gel-notice gel-notice--${shown.kind}`}
          aria-labelledby="gel-notice-title"
        >
          <div className="gel-notice__body">
            <h2 id="gel-notice-title" className="gel-notice__title">
              {title}
            </h2>
            <p className="gel-notice__text">{noticeText(shown, locale)}</p>
          </div>
          <IconButton
            size="xs"
            label={t("notice.close")}
            icon={<CloseIcon size={14} />}
            onClick={() => close(shown.id)}
          />
        </section>
      ) : null}
    </>
  );
}
