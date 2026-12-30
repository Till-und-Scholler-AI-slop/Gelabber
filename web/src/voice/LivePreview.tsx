// The preview image of a Live (GEL-222) where the channel list and the
// hint under the channel header name it. Decoration: what is live is said in words there.

import { useMediaQuery } from "../components/useMediaQuery.ts";
import { Tip, useTip, type TipPlace } from "../components/ui/Tooltip.tsx";
import type { ServerDetail } from "../servers/types.ts";
import { useLivePreview } from "./useLivePreview.ts";
import "./livePreview.css";

/** The picture in a tooltip's place, at a "Live" badge. */
export function LivePreviewCard({
  at,
  hide,
  picture,
}: {
  at: TipPlace;
  hide: () => void;
  picture: string;
}) {
  return (
    <Tip at={at} hide={hide} className="live-preview-card">
      <img src={picture} alt="" />
    </Tip>
  );
}

/** The small picture in the hint under the header, on wide screens only. */
export function LivePreviewThumb({
  server,
  person,
}: {
  server: ServerDetail;
  person: { userId: string; channelId: string } | null;
}) {
  const wide = useMediaQuery("(min-width: 801px)");
  const picture = useLivePreview(server, wide ? person : null);
  return picture ? <Thumb picture={picture} /> : null;
}

function Thumb({ picture }: { picture: string }) {
  const { trigger, at, hide } = useTip();
  return (
    <>
      <img
        className="live-preview-thumb"
        src={picture}
        alt=""
        aria-hidden="true"
        {...trigger}
      />
      {at ? <LivePreviewCard at={at} hide={hide} picture={picture} /> : null}
    </>
  );
}
