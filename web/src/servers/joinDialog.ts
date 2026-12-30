// "Server beitreten" over whatever page is open. An invite link opens it as
// well: only someone without a session sees the invite as a page.

import { create } from "zustand";

type JoinDialog = {
  open: boolean;
  /** What the field starts with: the code of the link that was followed. */
  code: string;
};

export const useJoinDialog = create<JoinDialog>(() => ({
  open: false,
  code: "",
}));

export function openJoinDialog(code = ""): void {
  useJoinDialog.setState({ open: true, code });
}

export function closeJoinDialog(): void {
  useJoinDialog.setState({ open: false });
}
