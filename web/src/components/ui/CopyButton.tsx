import type { ReactNode } from "react";

import { useT } from "../../i18n/catalog.ts";
import { common } from "../../i18n/catalogs/common.ts";
import { CheckIcon, CopyIcon } from "../Icons.tsx";
import { Button, type ButtonProps } from "./Button.tsx";
import { IconButton, type IconButtonProps } from "./IconButton.tsx";
import { useCopied } from "./useCopied.ts";
import "./ui.css";

/** The copy icon, for a moment after copying a check. */
function CopyMark({ copied, size }: { copied: boolean; size: number }) {
  return (
    <span className="ui-copy-icon" data-copied={copied} aria-hidden="true">
      <CopyIcon size={size} />
      <CheckIcon size={size} />
    </span>
  );
}

/**
 * What a copy control shows: its label and copy icon, or for a moment after
 * copying "Kopiert" and a check, crossfading in place. Both labels take the
 * same room, so nothing beside the control moves.
 */
export function CopyLabel({
  copied,
  children,
  iconSize = 16,
}: {
  copied: boolean;
  children: ReactNode;
  /** 0 for none. */
  iconSize?: number;
}) {
  const t = useT(common);
  return (
    <>
      {iconSize > 0 ? <CopyMark copied={copied} size={iconSize} /> : null}
      <span className="ui-copy-label" data-copied={copied}>
        <span aria-hidden={copied || undefined}>{children}</span>
        <span aria-hidden={!copied || undefined}>{t("copied")}</span>
      </span>
    </>
  );
}

/**
 * A button that copies: `onCopy` copies and resolves whether it worked.
 * Done, the button says "Kopiert" for a moment and, unless the caller
 * reports it itself (`announce={false}`), so does a status for screen
 * readers. A failure is the caller's to explain.
 */
export function CopyButton({
  onCopy,
  announce = true,
  iconSize,
  children,
  ...button
}: Omit<ButtonProps, "onClick" | "icon" | "children"> & {
  onCopy: () => Promise<boolean>;
  announce?: boolean;
  iconSize?: number;
  children: ReactNode;
}) {
  const t = useT(common);
  const { copied, flash } = useCopied();
  return (
    <>
      <Button
        {...button}
        onClick={() =>
          void onCopy().then((done) => {
            if (done) flash();
          })
        }
      >
        <CopyLabel copied={copied} iconSize={iconSize}>
          {children}
        </CopyLabel>
      </Button>
      {announce ? (
        <span role="status" className="sr-only">
          {copied ? t("copied") : ""}
        </span>
      ) : null}
    </>
  );
}

/** A {@link CopyButton} with only its icon. */
export function CopyIconButton({
  onCopy,
  ...button
}: Omit<IconButtonProps, "onClick" | "icon"> & {
  onCopy: () => Promise<boolean>;
}) {
  const t = useT(common);
  const { copied, flash } = useCopied();
  return (
    <>
      <IconButton
        {...button}
        icon={<CopyMark copied={copied} size={14} />}
        onClick={() =>
          void onCopy().then((done) => {
            if (done) flash();
          })
        }
      />
      <span role="status" className="sr-only">
        {copied ? t("copied") : ""}
      </span>
    </>
  );
}
