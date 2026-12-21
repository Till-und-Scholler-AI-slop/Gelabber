import { Link } from "@tanstack/react-router";

import { useSession } from "../auth/session.ts";
import { useT } from "../i18n/catalog.ts";
import { members } from "../i18n/catalogs/members.ts";
import type { PersonCall } from "../voice/activeCalls.ts";
import { useCallEntry } from "../voice/useCallEntry.ts";
import { useWatchLive } from "../voice/useWatchLive.ts";
import { LiveIcon, SpeakerIcon } from "./Icons.tsx";
import { Button } from "./ui/Button.tsx";

/** A profile's voice channel: "In Sofa" with "Beitreten", or "Live in Sofa"
 * with "Zuschauen". `named`: with the server's name, outside the server. */
export function ProfilePlace({
  userId,
  place: { server, channel, live },
  named = false,
  onLeave,
}: {
  userId: string;
  place: PersonCall;
  named?: boolean;
  /** Closes the profile as the channel opens. */
  onLeave?: (() => void) | undefined;
}) {
  const t = useT(members);
  const self = useSession((s) => s.user?.id) === userId;
  const watch = useWatchLive(server, { userId, channelId: channel.id, live });
  const entry = useCallEntry(server, channel, []);
  const join =
    !live && !self && entry.kind === "join"
      ? { label: entry.label, watch: entry.enter }
      : null;
  const offer = watch ?? join;
  const where = t(live ? "profile.liveIn" : "profile.inRoom", {
    channel: channel.name,
  });
  return (
    <div className="member-profile__place">
      <Link
        className="member-profile__room"
        to="/s/$serverId/c/$channelId"
        params={{ serverId: server.id, channelId: channel.id }}
        onClick={onLeave}
      >
        {live ? <LiveIcon size={20} /> : <SpeakerIcon size={20} />}
        {named ? `${where} · ${server.name}` : where}
      </Link>
      {offer ? (
        <Button
          size="sm"
          onClick={() => {
            onLeave?.();
            offer.watch();
          }}
        >
          {offer.label}
        </Button>
      ) : null}
    </div>
  );
}
