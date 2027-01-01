import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { CloseIcon } from "./Icons.tsx";
import {
  backdropClicks,
  closesOnBackdrop,
  focusLeftWith,
  requestClose,
  restoreFocus,
} from "./modalClose.ts";
import { IconButton } from "./ui/IconButton.tsx";
import { useLastOpen, usePresence } from "./ui/usePresence.ts";
import { useSheetDrag } from "./ui/useSheetDrag.ts";
import "./ui/ui.css";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";

type ModalProps = {
  open: boolean;
  onClose: () => void;
  title: string;
  /** What it is about, muted beside the title: a channel, a person. */
  about?: string;
  children: ReactNode;
  wide?: boolean;
  /** A search over a list (Picker): its field is the top row, and the title
   * is only read out. */
  search?: boolean;
  /** Wider still, for tables and forms with a label column. */
  large?: boolean;
  /** As large as the window lets it, for reading a whole file. */
  reader?: boolean;
  /** `alertdialog` for questions that interrupt, like a confirm. */
  role?: "dialog" | "alertdialog";
  /** Id of the element that explains the dialog. */
  describedBy?: string;
  /** Actions pinned under the scrolling body, in thumb reach on phones. */
  footer?: ReactNode;
  /**
   * Unsaved input: a backdrop click is ignored, and Esc or "Schließen"
   * asks before discarding it.
   */
  dirty?: boolean;
  /** Takes the focus when what opened the dialog is gone. */
  fallbackFocus?: () => void;
};

/**
 * Native `<dialog>` so focus trapping, Escape and the backdrop come from the
 * browser. The title stays put while the body scrolls, and "Schließen" is
 * always there. Under 640px it is a bottom sheet with a handle; dragged down
 * by it or the title, it does what Esc does. Closed, it lets go of the page
 * and focus at once, and stays drawn, inert and showing its last content, for
 * its exit.
 */
export function Modal({
  open,
  onClose,
  title,
  about,
  search = false,
  children,
  wide,
  large,
  reader,
  role,
  describedBy,
  footer,
  dirty = false,
  fallbackFocus,
}: ModalProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const openerRef = useRef<HTMLElement | null>(null);
  const titleId = useId();
  const t = useT(common);
  const latest = useRef({ open, onClose, fallbackFocus });
  useLayoutEffect(() => {
    latest.current = { open, onClose, fallbackFocus };
  });
  const close = () => void requestClose({ dirty, onClose });
  const drag = useSheetDrag(ref, open, close);
  const [backdrop] = useState(backdropClicks);
  const { mounted, state } = usePresence(open, ref);
  const [shownTitle, shownAbout, shownChildren, shownFooter] = useLastOpen(
    open,
    [title, about, children, footer] as const,
  );

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) {
      openerRef.current =
        document.activeElement instanceof HTMLElement
          ? document.activeElement
          : null;
      dialog.showModal();
    }
    if (!open && dialog.open) {
      // Closed right away, not after the exit: whatever the close led to
      // can take focus on the page at once (ui.css keeps it drawn).
      dialog.close();
      if (
        focusLeftWith(dialog, document.activeElement) &&
        !restoreFocus(openerRef.current)
      )
        latest.current.fallbackFocus?.();
      openerRef.current = null;
    }
  }, [open]);

  useEffect(() => {
    const dialog = ref.current;
    return () => {
      if (dialog?.open) dialog.close();
    };
  }, []);

  return (
    <dialog
      ref={ref}
      role={role === "alertdialog" ? role : undefined}
      aria-labelledby={about ? `${titleId} ${titleId}-about` : titleId}
      aria-describedby={describedBy}
      data-state={state}
      inert={!open && mounted}
      onCancel={(event) => {
        // A file field in it sends one that bubbles when its chooser is
        // dismissed.
        if (event.target !== event.currentTarget) return;
        event.preventDefault();
        event.stopPropagation();
        if (open) close();
      }}
      onClose={(event) => {
        // A browser may close a dialog without a cancel event (Chrome does
        // for a repeated Esc); keep the owner's state in step. The event is
        // queued, so it can arrive after the dialog was shown again (one
        // mounted open closes and reopens at once under StrictMode): a
        // dialog that is open by then was not closed.
        if (event.currentTarget.open) return;
        if (latest.current.open) latest.current.onClose();
      }}
      onPointerDown={backdrop.press}
      onClick={(event) => {
        if (
          backdrop.onDialog(event) &&
          open &&
          closesOnBackdrop(
            event,
            event.currentTarget.getBoundingClientRect(),
            dirty,
          )
        )
          onClose();
      }}
      className={[
        "gel-modal",
        wide ? "gel-modal--wide" : null,
        search ? "gel-modal--search" : null,
        large ? "gel-modal--large" : null,
        reader ? "gel-modal--reader" : null,
      ]
        .filter(Boolean)
        .join(" ")}
    >
      {mounted ? (
        <>
          <div className="ui-sheet__grip" aria-hidden="true" {...drag} />
          <header
            className={search ? "sr-only" : "gel-modal__header"}
            {...drag}
          >
            <h2 id={titleId}>{shownTitle}</h2>
            {shownAbout ? (
              <span id={`${titleId}-about`} className="gel-modal__about">
                {shownAbout}
              </span>
            ) : null}
          </header>
          <div className="gel-modal__body">{shownChildren}</div>
          {shownFooter ? (
            <footer className="gel-modal__footer">{shownFooter}</footer>
          ) : null}
          {/* Last in the DOM, so a dialog still opens on its first field;
              drawn in the header's corner. */}
          <IconButton
            className="gel-modal__close"
            label={t("close")}
            icon={<CloseIcon size={16} />}
            onClick={close}
          />
        </>
      ) : null}
    </dialog>
  );
}
