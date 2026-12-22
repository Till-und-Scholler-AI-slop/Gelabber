// Sending an invite link to a friend (GEL-123): into the direct message
// with them, as an ordinary message of the sender.

import type { QueryClient } from "@tanstack/react-query";

import { ApiError } from "../api/client.ts";
import { apiErrorMessage, errorMessage } from "../auth/rules.ts";
import { stampHolds, type ScopeStamp } from "../auth/scope.ts";
import { openDm } from "../dms/api.ts";
import { cacheOpenedDm } from "../dms/queries.ts";
import type { DirectMessage } from "../dms/types.ts";
import { createMessage } from "./api.ts";
import { applyMessageCreated } from "./queries.ts";
import { refreshChatWorkflows } from "./readState.ts";
import { sendFailure } from "./sendFailure.ts";

/** Opens or creates the DM with `friendId` and posts `link` into it. Null
 * once it is there, else why not. A retry with the same `nonce` posts a
 * link whose answer was lost only once. */
export async function sendInvite(
  client: QueryClient,
  stamp: ScopeStamp | undefined,
  friendId: string,
  link: string,
  nonce: string,
): Promise<string | null> {
  let dm: DirectMessage;
  try {
    dm = await openDm(friendId);
  } catch (error) {
    return error instanceof ApiError
      ? apiErrorMessage(error)
      : errorMessage("internal");
  }
  cacheOpenedDm(client, stamp, dm);
  try {
    const message = await createMessage(
      dm.id,
      link,
      [],
      undefined,
      undefined,
      nonce,
    );
    if (stampHolds(stamp))
      applyMessageCreated(
        client,
        stamp.userId,
        stamp.generation,
        dm.id,
        message,
      );
    return null;
  } catch (error) {
    return sendFailure(error, "bind", false).text;
  } finally {
    if (stampHolds(stamp)) void refreshChatWorkflows(client, stamp, dm.id);
  }
}
