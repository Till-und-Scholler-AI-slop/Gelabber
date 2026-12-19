// The dialog with the account's scheduled messages, mounted once in the app
// shell. Its content is a chunk of its own.

import { useEffect, useState } from "react";

import { lazyPart } from "../components/lazyPart.tsx";
import { Modal } from "../components/Modal.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { closeScheduled, useScheduledDialog } from "./dialogStore.ts";

const ScheduledListPart = lazyPart(
  () => import("./ScheduledList.tsx").then((module) => module.ScheduledList),
  () => translate(chat, "list.failed"),
);

export function ScheduledDialog() {
  const t = useT(chat);
  const tc = useT(common);
  const open = useScheduledDialog((state) => state.open);
  const [dirty, setDirty] = useState(false);
  // Open when its account left: not for the next one.
  useEffect(() => closeScheduled, []);
  return (
    <Modal
      open={open}
      onClose={closeScheduled}
      title={t("schedule.title")}
      large
      dirty={dirty}
    >
      {open ? (
        <ScheduledListPart.Component
          onDirty={setDirty}
          fallback={<p className="scheduled-note">{tc("loading")}</p>}
        />
      ) : null}
    </Modal>
  );
}
