// The dialog with the messages saved for later, mounted once in the app
// shell with the question when to remind. Its content is a chunk of its own.

import { useEffect } from "react";

import { lazyPart } from "../components/lazyPart.tsx";
import { Modal } from "../components/Modal.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import {
  closeBookmarkDialogs,
  closeSaved,
  useBookmarkDialogs,
} from "./dialogStore.ts";
import { ReminderDialog } from "./ReminderDialog.tsx";

const SavedListPart = lazyPart(
  () => import("./SavedList.tsx").then((module) => module.SavedList),
  () => translate(chat, "list.failed"),
);

export function BookmarkDialogs() {
  const t = useT(chat);
  const tc = useT(common);
  const open = useBookmarkDialogs((state) => state.list);
  // Close on unmount, so the next account starts with them closed.
  useEffect(() => closeBookmarkDialogs, []);
  return (
    <>
      <Modal
        open={open}
        onClose={closeSaved}
        title={t("bookmarks.title")}
        large
      >
        {open ? (
          <SavedListPart.Component
            fallback={<p className="saved-note">{tc("loading")}</p>}
          />
        ) : null}
      </Modal>
      <ReminderDialog />
    </>
  );
}
