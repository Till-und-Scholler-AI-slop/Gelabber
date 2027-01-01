// "+" over the member list of the call one is in, the same as the one on
// its stage (VoiceRoom.tsx, which holds the dialog).

import { PlusIcon } from "../components/Icons.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { usePreview } from "../servers/preview.ts";
import { useRinging } from "./ringing.ts";
import { useVoice } from "./voiceStore.ts";

export function RingButton({
  serverId,
  channelId,
}: {
  serverId: string;
  channelId: string;
}) {
  const t = useT(voice);
  const preview = usePreview(serverId) !== null;
  const here = useVoice(
    (state) =>
      state.status === "joined" &&
      state.serverId === serverId &&
      state.channelId === channelId,
  );
  if (!here || preview) return null;
  return (
    <IconButton
      size="sm"
      label={t("ring.open")}
      icon={<PlusIcon size={16} />}
      onClick={() => useRinging.setState({ channelId })}
    />
  );
}
