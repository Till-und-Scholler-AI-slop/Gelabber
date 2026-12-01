// Exact automated scopes. Required manual/environment gates remain in full-suite reports.
export const profiles = {
  media: {
    suite: "media",
    cases: [
      "voice-only-duplex-single-source",
      "live-watch-in-room-default-autoplay",
      "late-watch-after-30s",
      "media-ws-capture-preserving-recovery",
      "gateway-only-preserves-peer",
      "offline-8s-no-new-capture-gesture",
      "watch-navigation-channel-binding-global-controls",
      "several-live-at-once-in-room",
      "20-live-start-stop-bounded-client-resources",
      "cancelled-live-picker-keeps-voice-no-ghost",
      "camera-live-source-identity",
      "autoplay-rejection-visible-click-retry",
      "forced-track-arrival-reorder-source-identity",
      "rejected-native-sdp-keeps-voice-other-source-no-ghost",
      "session-audio-mute-deafen-volume-playback-retry",
      "live-sound-volume-mute-deafen",
      "active-call-responsive-controls",
      "receive-loss-one-viewer-steps-down",
    ],
    // Scenarios of the suite this profile leaves out, each with its reason;
    // run.mjs prints them at the start of the run. None at present.
    leftOut: {},
    // Known to fail, each with the issue that ends it and its reason (and
    // site): such a FAIL keeps the gate green; another FAIL or a PASS turns
    // it red, a PASS until the entry goes (selection.mjs).
    expectedFailures: {
      "receive-loss-one-viewer-steps-down": {
        issue: "GEL-489",
        reason: "lossy-viewer-did-not-recover",
        site: "receive-loss.mjs:423",
      },
    },
  },
  core: {
    suite: "core",
    cases: [
      "account-session-reload-login",
      "channel-chat-create-edit-delete-converges",
      "new-dm-connected-recipient-discovers-without-refetch",
      "new-message-request-connected-recipient-discovers-without-refetch",
      "channel-jpeg-png-webp-bind-reload-byte-equal",
      "dm-jpeg-png-webp-bind-reload-byte-equal",
      "background-event-before-first-open-55-history-paging",
      "initial-history-error-visible-bounded-retry",
      "failed-send-navigation-retains-own-retry",
      "two-tabs-account-switch-delayed-401",
      "two-tabs-account-switch-delayed-403",
      "private-dm-foreign-discovery-subscription-denied",
    ],
  },
  "core-faults": {
    suite: "core",
    cases: [
      "two-parallel-sends-navigation-retry",
      "committed-send-gateway-timeout-no-duplicate-retry",
      "edit-delete-failure-row-scoped-rollback",
      "rest-ws-reordering-edit-delete-rollback",
      "paging-error-data-preservation",
      "upload-abort-retains-text-file-retry",
      "upload-account-switch-no-foreign-bind",
      "redis-epoch-replay-window-reset",
      "redis-pubsub-outage-durable-outbox-convergence",
      "storage-delete-outage-durable-cleanup",
      "upload-abandoned-object-cleanup",
      "slow-reader-bounded-memory",
      "ban-invite-join-race",
    ],
  },
  "media-faults": {
    suite: "media",
    cases: ["api-redis-outage-live-lease-recovery"],
  },
  access: {
    suite: "access",
    cases: [
      "leave-revokes-existing-gateway-active-sfu-and-held-ticket",
      "kick-revokes-existing-gateway-active-sfu-and-held-ticket",
      "ban-revokes-existing-gateway-active-sfu-and-held-ticket",
      "logout-revokes-existing-gateway-active-sfu-and-held-ticket",
      "logout-other-independent-session-survives",
      "channel-server-delete-active-sockets",
    ],
  },
};
