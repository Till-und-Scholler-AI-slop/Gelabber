import {
  CatchBoundary,
  Link,
  Outlet,
  useParams,
  useRouterState,
} from "@tanstack/react-router";

import { useReadBridge } from "../messages/readState.ts";
import { useUnreadIndicators } from "../messages/unreadIndicators.ts";
import { useDisplaySettingsBridge } from "../messages/displaySettings.ts";
import { useNotificationSettingsBridge } from "../messages/notificationSettings.ts";
import { useSession } from "../auth/session.ts";
import { useAccountLocaleBridge } from "../i18n/account.ts";
import { useJoinNoticeBridge } from "../discover/joinNotices.ts";
import { useDirectoryBridge } from "../discover/queries.ts";
import { BookmarkDialogs } from "../bookmarks/BookmarkDialogs.tsx";
import { useBookmarksBridge } from "../bookmarks/queries.ts";
import { useReminderNoticeBridge } from "../bookmarks/reminderNotices.ts";
import { useEventNoticeBridge } from "../events/notices.ts";
import { useBlocksBridge } from "../blocks/queries.ts";
import { useNicknamesBridge } from "../people/nicknames.ts";
import { usePrivacyBridge } from "../account/privacy.ts";
import { NicknameHost } from "../people/NicknameDialog.tsx";
import { ModerationHost } from "./MemberActions.tsx";
import { useRequestNoticeBridge } from "../friends/notices.ts";
import { useFriendsBridge } from "../friends/queries.ts";
import { NoticeBanner } from "../notice/NoticeBanner.tsx";
import { ThemePreviewBar } from "../theme/ThemePreviewBar.tsx";
import { useNoticeBridge } from "../notice/queries.ts";
import { useOperatorBridge } from "../operator/queries.ts";
import { useOperatorInboxBridge } from "../operatorMessages/queries.ts";
import { useReactionNoticeBridge } from "../messages/reactionNotices.ts";
import { FeedbackDialog } from "../feedback/FeedbackDialog.tsx";
import { CameraPreviewHost } from "../voice/CameraPreview.tsx";
import { FloatingLiveHost } from "../voice/FloatingLiveHost.tsx";
import { PopoutHost } from "../voice/PopoutHost.tsx";
import { useVoice } from "../voice/session.ts";
import { hasActiveMedia } from "../voice/voiceStore.ts";
import { useCallMediaMetadata } from "../voice/useCallMediaMetadata.ts";
import { useLiveNotices } from "../voice/useLiveNotices.ts";
import { useRingNotices } from "../voice/useRingNotices.ts";
import { useCallWakeLock } from "../voice/wakeLock.ts";
import {
  useAuthenticatedSubscriptions,
  useGatewaySession,
} from "../ws/useGateway.ts";
import { useIdlePresence } from "../ws/useLive.ts";
import { usePushSubscription } from "../pwa/push.ts";
import { useNotifiersBridge } from "../pwa/notifiers.ts";
import { usePresenceModeBridge } from "../presence/mode.ts";
import { useMessageToastsBridge } from "../messages/useMessageToasts.ts";
import { RouteErrorPage } from "../pages/RouteErrorPage.tsx";
import { useWhatsNewNotice } from "../whatsNew/useWhatsNewNotice.ts";
import { ConfirmHost } from "./ConfirmHost.tsx";
import { ConnectionNotice } from "./ConnectionNotice.tsx";
import { DropHint } from "./DropHint.tsx";
import { NotificationOffer } from "./NotificationOffer.tsx";
import { useOfferAtBottom } from "./offerPlacement.ts";
import { VersionGate, VersionNotice } from "./VersionNotice.tsx";
import "./topNotices.css";
import { InvitePromptHost } from "./InviteDialog.tsx";
import { isChromeLongPress } from "./longPress.ts";
import { JoinDialogHost } from "./JoinServerForm.tsx";
import { ListingCardHost } from "./ListingCardHost.tsx";
import { MessageToasts } from "./MessageToasts.tsx";
import { NotificationSettingsHost } from "./NotificationSettingsDialog.tsx";
import { Toasts } from "./Toasts.tsx";
import { UsernamePrompt } from "./UsernamePrompt.tsx";
import { ProfileHost } from "./UserProfileDialog.tsx";
import { usePageFocusReport } from "./usePageFocusReport.ts";
import { VoiceSessionControls } from "./VoiceSessionControls.tsx";
import { SessionRecoveryNotice } from "./SessionRecoveryNotice.tsx";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { useForumBridge } from "../forums/queries.ts";
import { useOutbox } from "../messages/queries.ts";
import { ForwardHost } from "./ForwardDialog.tsx";
import { ReportHost } from "../reports/ReportDialog.tsx";
import { useReportBridge } from "../reports/queries.ts";
import { useScheduledBridge } from "../scheduled/queries.ts";
import { useRailBridge } from "../servers/rail.ts";
import { ScheduledDialog } from "../scheduled/ScheduledDialog.tsx";

function AuthenticatedRealtime() {
  useAuthenticatedSubscriptions();
  useReadBridge();
  useUnreadIndicators();
  useNotificationSettingsBridge();
  useAccountLocaleBridge();
  useDirectoryBridge();
  useFriendsBridge();
  useRequestNoticeBridge();
  useJoinNoticeBridge();
  useBlocksBridge();
  useNicknamesBridge();
  usePrivacyBridge();
  useRailBridge();
  useScheduledBridge();
  useBookmarksBridge();
  useReminderNoticeBridge();
  useEventNoticeBridge();
  useNoticeBridge();
  useOperatorBridge();
  useOperatorInboxBridge();
  useReactionNoticeBridge();
  useReportBridge();
  useForumBridge();
  return null;
}

export function AppShell() {
  const t = useT(shell);
  const user = useSession((state) => state.user);
  const workspace = useRouterState({
    select: (state) =>
      state.matches.some(
        (match) =>
          match.routeId === "/workspace" ||
          // An unknown address keeps the frame for whoever is signed in.
          (match.routeId === "/$" && user !== null),
      ),
  });
  const pathname = useRouterState({
    select: (state) => state.location.pathname,
  });
  const bare = useRouterState({
    select: (state) => state.matches.some((match) => match.staticData.bare),
  });
  const activeMedia = useVoice(hasActiveMedia);
  useGatewaySession(user?.id ?? null);
  useIdlePresence(user?.id ?? null);
  // The conversation on screen, said with the focus (GEL-125).
  usePageFocusReport(user?.id ?? null);
  // The channel on the page: the floating view stays off its call's page.
  const shownChannel = useParams({ strict: false }).channelId ?? null;
  useNotifiersBridge(user?.id ?? null);
  // Sends that wait for the connection go once it is back (GEL-306).
  useOutbox(user?.id ?? null);
  usePresenceModeBridge(user?.id ?? null);
  useDisplaySettingsBridge(user?.id ?? null);
  usePushSubscription(user?.id ?? null);
  useMessageToastsBridge();
  useLiveNotices();
  useRingNotices();
  useWhatsNewNotice(user?.id ?? null);
  useCallWakeLock(useVoice((state) => state.status === "joined"));
  useCallMediaMetadata();
  // On a phone the offer sits at the bottom, with the toasts (GEL-514).
  const offerAtBottom = useOfferAtBottom();
  const offer = user ? <NotificationOffer userId={user.id} /> : null;

  return (
    <div
      className={`app-shell ${workspace ? "app-shell-workspace" : ""} ${activeMedia ? "has-active-media" : ""}`}
      onContextMenu={(event) => {
        // Android's link and image menu; index.css covers selection and iOS.
        if (
          isChromeLongPress(
            event.nativeEvent,
            window.matchMedia("(pointer: coarse)").matches,
          )
        )
          event.preventDefault();
      }}
    >
      <a
        className="shell-skip-link"
        href={workspace ? "#workspace-content" : "#app-content"}
      >
        {t("skipLink")}
      </a>
      {!workspace && !bare ? (
        <header className="app-header">
          <div className="flex h-full items-center justify-between px-4">
            <Link to="/" className="text-lg font-semibold tracking-tight">
              Gelabber{/* i18n-ok */}
            </Link>
          </div>
        </header>
      ) : null}
      {/* Before the page in the tab order: what they offer is reached
          first, not after the whole workspace. */}
      <div className="gel-top-notices">
        {user ? <ConnectionNotice /> : null}
        <VersionNotice />
        {user ? <NoticeBanner key={user.id} /> : null}
        {user ? <ThemePreviewBar /> : null}
        {offerAtBottom ? null : offer}
      </div>
      <div id="app-content" tabIndex={workspace ? undefined : -1}>
        {/* A page that throws leaves the call controls and toasts in place. */}
        <CatchBoundary
          getResetKey={() => pathname}
          errorComponent={RouteErrorPage}
        >
          <VersionGate>
            <SessionRecoveryNotice>
              <Outlet />
            </SessionRecoveryNotice>
          </VersionGate>
        </CatchBoundary>
      </div>
      {user ? <AuthenticatedRealtime key={user.id} /> : null}
      <Toasts>{offerAtBottom ? offer : null}</Toasts>
      <MessageToasts />
      <ConfirmHost />
      <DropHint signedIn={user !== null} />
      {user ? (
        <NotificationSettingsHost key={`notifications-${user.id}`} />
      ) : null}
      {user ? <InvitePromptHost /> : null}
      {user ? <JoinDialogHost key={`join-${user.id}`} /> : null}
      {user ? <ReportHost key={`report-${user.id}`} /> : null}
      {user ? <ProfileHost key={`profile-${user.id}`} /> : null}
      {user ? <ListingCardHost key={`listing-${user.id}`} /> : null}
      {user ? <NicknameHost key={`nickname-${user.id}`} /> : null}
      {user ? <ModerationHost key={`moderation-${user.id}`} /> : null}
      {user ? <ForwardHost key={`forward-${user.id}`} /> : null}
      {user ? <FeedbackDialog key={`feedback-${user.id}`} /> : null}
      {user ? <ScheduledDialog key={`scheduled-${user.id}`} /> : null}
      {user ? <BookmarkDialogs key={`bookmarks-${user.id}`} /> : null}
      {user && workspace ? (
        <UsernamePrompt key={`username-${user.id}`} user={user} />
      ) : null}
      {user ? <FloatingLiveHost shownChannel={shownChannel} /> : null}
      {user ? <PopoutHost /> : null}
      {user ? <VoiceSessionControls /> : null}
      {user ? <CameraPreviewHost /> : null}
    </div>
  );
}
