import { useSession } from "../auth/store.ts";
import { clearLanding, useLanding } from "./landing.ts";
import { SHARE_FOR_MS, waitingShare } from "./store.ts";

/**
 * Keeps a waiting share (GEL-348) with the account it belongs to for the
 * life of the page: it is deleted when that account signs out or another
 * comes into use, and once its time is up.
 */
export function followShare(): () => void {
  let inUse: string | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  const settle = async () => {
    const { status, user } = useSession.getState();
    // The server has not said yet who is signed in.
    if (status === "unknown") return;
    const left = inUse !== user?.id ? inUse : null;
    inUse = user?.id ?? null;
    if (left) clearLanding();
    const share = await waitingShare(inUse, left);
    if (stopped) return;
    if (!share) useLanding.setState({ given: null });
    clearTimeout(timer);
    if (share)
      timer = setTimeout(
        () => void settle(),
        share.at + SHARE_FOR_MS - Date.now(),
      );
  };
  void settle();
  const stop = useSession.subscribe((now, before) => {
    if (now.status !== before.status || now.user?.id !== before.user?.id)
      void settle();
  });
  return () => {
    stopped = true;
    clearTimeout(timer);
    stop();
  };
}
