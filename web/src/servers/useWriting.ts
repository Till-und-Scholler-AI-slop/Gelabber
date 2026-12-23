import { useUserId } from "../auth/scope.ts";
import { useT } from "../i18n/catalog.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { can } from "./permissions.ts";
import { usePreview } from "./preview.ts";
import { onlyRolesNote, talksIn } from "./roles.ts";
import { holdSentence, useActiveHold } from "./timeout.ts";
import type { Channel, ServerDetail } from "./types.ts";

/** Whether the reader writes in a channel, and what else holds there. */
export function useWriting(server: ServerDetail, channel: Channel) {
  const userId = useUserId();
  const tr = useT(rolesCatalog);
  // A role preview (GEL-110) shows where the role would write, and sends
  // nothing.
  const preview = usePreview(server.id) !== null;
  // A text channel may let only some roles write (GEL-92); a voice
  // channel's list is who speaks, and its chat follows `send_messages`.
  const talk =
    channel.kind === "voice" ? null : talksIn(server, userId, channel);
  const held = can(server, "send_messages");
  const writes = held && (talk === null || talk.talks);
  // A timeout (GEL-113), rules not accepted yet (GEL-160) or a new member's
  // waiting period (GEL-157) holds back writing and reacting.
  const hold = useActiveHold(server);
  return {
    canWrite: writes && !preview && !hold,
    /** Why not, where the channel says why. */
    readOnlyNote: hold
      ? holdSentence(hold)
      : held && talk && !talk.talks
        ? onlyRolesNote("write", talk.roles)
        : preview && writes
          ? tr("preview.composer")
          : undefined,
    preview,
    writes,
    /** Nothing keeps the reader from reacting and attaching files but the
     * rights to do so. */
    acts: !preview && !hold,
  };
}
