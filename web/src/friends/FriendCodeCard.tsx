// The signed-in user's friend code with copy and regenerate (#563), and its
// link as text, QR code and, on phones, the share sheet (GEL-285). Shown on
// the friend list and in the settings area "Profil".

import { useId, useState } from "react";

import { confirmAction } from "../components/confirm.ts";
import { ShareIcon } from "../components/Icons.tsx";
import { PHONE_LAYOUT } from "../components/offerPlacement.ts";
import { QrCode } from "../components/QrCode.tsx";
import { notify } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { CopyButton } from "../components/ui/CopyButton.tsx";
import { useMediaQuery } from "../components/useMediaQuery.ts";
import { useT } from "../i18n/catalog.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { canShare, copyText, share } from "../servers/clipboard.ts";
import { friendLink } from "./code.ts";
import { useFriendCode, useRegenerateFriendCode } from "./queries.ts";
import "./friends.css";

export function FriendCodeCard() {
  const t = useT(friendsCatalog);
  const qrId = useId();
  const { data } = useFriendCode();
  const regenerate = useRegenerateFriendCode();
  const [qrShown, setQrShown] = useState(false);
  // The share sheet is a phone's way; desktops copy the link.
  const phone = useMediaQuery(PHONE_LAYOUT);
  const code = data?.code;
  const link = code ? friendLink(location.origin, code) : null;
  const copy = async (text: string | null, failed: string) => {
    if (!text) return false;
    const done = await copyText(text);
    if (!done) notify(failed);
    return done;
  };
  const renew = async () => {
    const ok = await confirmAction({
      title: t("code.regenerateConfirm"),
      message: t("code.regenerateHint"),
      confirmLabel: t("code.regenerate"),
    });
    if (ok) regenerate.mutate();
  };
  return (
    <section className="friend-code" aria-labelledby="friend-code-title">
      <h2 id="friend-code-title">{t("code.title")}</h2>
      <p className="friend-code__hint">{t("code.hint")}</p>
      <div className="friend-code__row">
        <output className="friend-code__value" aria-live="polite">
          {code ?? t("code.loading")}
        </output>
        <CopyButton
          size="sm"
          disabled={!code}
          onCopy={() => copy(code ?? null, t("code.copyFailed"))}
        >
          {t("code.copy")}
        </CopyButton>
        <CopyButton
          size="sm"
          disabled={!link}
          onCopy={() => copy(link, t("code.linkCopyFailed"))}
        >
          {t("code.copyLink")}
        </CopyButton>
        <Button
          size="sm"
          disabled={!link}
          aria-expanded={qrShown}
          aria-controls={qrId}
          onClick={() => setQrShown((shown) => !shown)}
        >
          {t("code.qr")}
        </Button>
        {phone && canShare() ? (
          <Button
            size="sm"
            icon={<ShareIcon size={16} />}
            disabled={!link}
            onClick={() => {
              if (link) void share({ title: t("code.shareTitle"), url: link });
            }}
          >
            {t("code.share")}
          </Button>
        ) : null}
      </div>
      {qrShown && link ? (
        <figure id={qrId} className="friend-code__qr">
          <QrCode text={link} label={t("code.qrLabel")} />
          <figcaption>{link}</figcaption>
        </figure>
      ) : null}
      <div className="friend-code__renew">
        <Button
          size="sm"
          variant="ghost"
          disabled={!code || regenerate.isPending}
          onClick={() => void renew()}
        >
          {t("code.regenerate")}
        </Button>
        <p className="friend-code__hint">{t("code.renewHint")}</p>
      </div>
    </section>
  );
}
