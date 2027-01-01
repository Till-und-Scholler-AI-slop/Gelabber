import { useEffect, type RefObject } from "react";

import {
  closeLookUp,
  setLookUpBeside,
  useLookUp,
  type LookUpTab,
} from "./memberPanelState.ts";
import { memberListShown } from "./sidebarLayout.ts";
import { useWiderThan } from "./useWiderThan.ts";

/** From this width of the pane the look-up stands beside its content. */
const BESIDE = 640;

/** The look-up of the conversation in `pane`: its tab while it is open, and
 * whether it stands beside the content, in the member list's room, or in its
 * place. */
export function useLookUpPlace(
  scope: string,
  pane: RefObject<HTMLElement | null>,
): { tab: LookUpTab | null; beside: boolean; covers: boolean } {
  const tab = useLookUp(scope);
  const open = tab !== null;
  const beside = useWiderThan(pane, BESIDE);
  useEffect(() => {
    if (!open || !beside) return;
    setLookUpBeside(true);
    const gone = memberListShown();
    return () => {
      setLookUpBeside(false);
      gone();
    };
  }, [open, beside]);
  useEffect(() => () => closeLookUp(scope), [scope]);
  return { tab, beside, covers: open && !beside };
}
