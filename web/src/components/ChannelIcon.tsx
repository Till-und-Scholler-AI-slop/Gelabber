import type { ChannelKind } from "../servers/types.ts";
import { ForumIcon, HashIcon, ImageIcon, SpeakerIcon } from "./Icons.tsx";

const ICONS = {
  text: HashIcon,
  voice: SpeakerIcon,
  forum: ForumIcon,
  media: ImageIcon,
};

/** The icon a channel has beside its name. A kind this client does not know
 * (a newer server's) looks like a text channel. */
export function ChannelIcon({
  kind,
  ...rest
}: {
  kind: ChannelKind;
  size?: number;
  className?: string;
}) {
  const Icon = ICONS[kind] ?? HashIcon;
  return <Icon {...rest} />;
}
