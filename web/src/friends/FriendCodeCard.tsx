// The signed-in user's friend code (#563): its link to copy, as a QR code
// and, on phones, for the share sheet (GEL-285).

import { confirmAction } from "../components/confirm.ts";
import { ShareIcon } from "../components/Icons.tsx";
import { MoreButton } from "../components/MoreButton.tsx";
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
  const { data } = useFriendCode();
  const regenerate = useRegenerateFriendCode();
  // The share sheet is a phone's way; desktops copy the link.
  const phone = useMediaQuery(PHONE_LAYOUT);
  const code = data?.code;
  const link = code ? friendLink(location.origin, code) : null;
  const copyLink = async () => {
    if (!link) return false;
    const done = await copyText(link);
    if (!done) notify(t("code.linkCopyFailed"));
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
      <div className="friend-code__main">
        <h2 id="friend-code-title">{t("code.title")}</h2>
        <output className="friend-code__value" aria-live="polite">
          {code ?? t("code.loading")}
        </output>
        <div className="friend-code__row">
          <CopyButton size="sm" disabled={!link} onCopy={copyLink}>
            {t("code.copyLink")}
          </CopyButton>
          {phone && canShare() ? (
            <Button
              size="sm"
              icon={<ShareIcon size={16} />}
              disabled={!link}
              onClick={() => {
                if (link)
                  void share({ title: t("code.shareTitle"), url: link });
              }}
            >
              {t("code.share")}
            </Button>
          ) : null}
          <MoreButton
            label={t("code.more")}
            disabled={!code || regenerate.isPending}
            entries={[
              {
                kind: "item",
                label: t("code.regenerate"),
                onSelect: () => void renew(),
              },
            ]}
          />
        </div>
      </div>
      {link ? <QrCode text={link} label={t("code.qrLabel")} /> : null}
    </section>
  );
}
