import { isPlainClick } from "./plainClick.ts";
import { HashIcon, SpeakerIcon } from "./Icons.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { conversationPath } from "../messages/appLinks.ts";
import { useKnownChannels } from "../servers/knownChannels.ts";

/** A channel linked in a message (GEL-338): its icon and the name it has
 * now, a link to its page. One the reader does not see has no name and
 * leads nowhere. */
export function ChannelMention({
  channelId,
  interactive,
  openInApp,
}: {
  channelId: string;
  interactive: boolean;
  /** Goes to a page of the app; false where there is no router. */
  openInApp: (path: string) => boolean;
}) {
  const t = useT(chat);
  const channel = useKnownChannels().find(
    ({ id }) => id.toLowerCase() === channelId,
  );
  if (!channel)
    return (
      <span className="lr-mention lr-mention--channel is-unknown">
        {t("channel.unknown")}
      </span>
    );
  const Icon = channel.kind === "voice" ? SpeakerIcon : HashIcon;
  const label = (
    <>
      <Icon size={14} />
      {channel.name}
    </>
  );
  if (!interactive)
    return <span className="lr-mention lr-mention--channel">{label}</span>;
  const path = conversationPath({
    serverId: channel.server_id,
    channelId: channel.id,
  });
  return (
    <a
      href={path}
      className="lr-mention lr-mention--channel"
      onClick={(event) => {
        if (isPlainClick(event) && openInApp(path)) event.preventDefault();
      }}
    >
      {label}
    </a>
  );
}
