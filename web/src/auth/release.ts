// Tear down everything that belongs to one signed-in user. Device and
// interface preferences stay; account themes switch with the identity.

import { bindDraftAccount } from "../messages/drafts.ts";
import { bindDisplayAccount } from "../messages/displaySettings.ts";
import { bindEmojiToneAccount } from "../messages/emojiTone.ts";
import { bindEmojiUsageAccount } from "../messages/emojiUsage.ts";
import { bindThemeAccount } from "../theme/account.ts";
import { resetEditDrafts } from "../components/editDrafts.ts";
import { clearToasts } from "../components/toasts.ts";
import { clearMessageToasts } from "../messages/toasts.ts";
import { stopVoicePlayback } from "../messages/voicePlayer.ts";
import { bindOutboxAccount } from "../messages/outbox.ts";
import {
  resetPendingMessages,
  restorePendingMessages,
} from "../messages/pending.ts";
import { dropForeignUserQueries, setQueryScope } from "../queryClient.ts";
import { endPreview } from "../servers/preview.ts";
import { stopCallSounds } from "../voice/callSounds.ts";
import { bindLiveVolumeAccount } from "../voice/liveVolume.ts";
import { bindUserVolumeAccount } from "../voice/userVolume.ts";
import { forgetLeftCall, leaveVoice } from "../voice/session.ts";
import { resetVoiceRoster } from "../voice/roster.ts";
import { getGateway } from "../ws/client.ts";
import { resetLiveStores } from "../ws/live.ts";
import { nextScopeGeneration } from "./scope.ts";

/**
 * Run on explicit logout, a 401, and any other identity change. `nextUserId`
 * is the account that now owns the tab, or null when nobody is signed in.
 */
export function releaseUserScope(nextUserId: string | null): void {
  const generation = nextScopeGeneration();
  bindThemeAccount(nextUserId);
  bindDraftAccount(nextUserId);
  bindOutboxAccount(nextUserId);
  bindUserVolumeAccount(nextUserId);
  bindLiveVolumeAccount(nextUserId);
  bindEmojiUsageAccount(nextUserId);
  bindEmojiToneAccount(nextUserId);
  bindDisplayAccount(nextUserId);
  setQueryScope(nextUserId, generation);
  // Stop local media first so a still-open socket can send leave, then drop
  // topics and resume cursors so the next account cannot resume A's seq.
  leaveVoice();
  forgetLeftCall();
  stopCallSounds();
  stopVoicePlayback();
  getGateway().resetSession();
  dropForeignUserQueries();
  resetPendingMessages();
  // The account's sends a reload interrupted (GEL-306).
  restorePendingMessages();
  endPreview();
  resetEditDrafts();
  clearMessageToasts();
  clearToasts();
  resetLiveStores();
  resetVoiceRoster();
}
