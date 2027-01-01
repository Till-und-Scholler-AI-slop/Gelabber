import type { VoiceDeps } from "./session.ts";

/** A gateway for `configureVoice` that says nothing, and hands `send` what
 * the call sends. */
export const silentGateway = (
  send: VoiceDeps["gateway"]["send"] = () => {},
): VoiceDeps["gateway"] => ({
  send,
  onSig: () => () => {},
  onErr: () => () => {},
  onReady: () => () => {},
  onResync: () => () => {},
  onPathDoubt: () => () => {},
  check: () => {},
  onAccount: () => () => {},
  silent: () => false,
  reconnect: () => {},
});
