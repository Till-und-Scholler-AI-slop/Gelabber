// Wire shapes of `/api/dms` (see `backend/api/src/dms`).

export type DmPeer = {
  id: string;
  /** Empty for a deleted account. */
  name: string;
  avatar_url: string | null;
  /** The account was deleted (GEL-291): the DM stays readable and takes
   * nothing new. Absent otherwise. */
  deleted?: boolean;
};

/** A 1:1 DM as the signed-in user sees it. `peer` is the other person. */
export type DirectMessage = {
  id: string;
  kind: "dm";
  created_at: string;
  peer: DmPeer;
  /** Set while the DM is a message request (#563); absent once accepted. */
  request?: DmRequest;
  /** The signed-in user blocks the peer (#565): unblock to write. A peer
   *  who blocks the signed-in user is not told (#619): nothing marks it. */
  blocked?: boolean;
};

/**
 * A pending message request. `incoming`: the peer started it and waits for
 * an answer. Otherwise the signed-in user sent it and may write `remaining`
 * more text-only messages until it is accepted.
 */
export type DmRequest = {
  incoming: boolean;
  remaining: number;
};

/** Messages a request may carry until it is accepted: `MAX_MESSAGES` in
 *  `backend/api/src/dms/request.rs`. */
export const REQUEST_MESSAGE_LIMIT = 3;
