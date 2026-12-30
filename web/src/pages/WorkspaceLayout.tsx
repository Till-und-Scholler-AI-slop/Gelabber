// URL-selected workspace. Queries and cache eviction retain their existing scope.
import { useQueryClient } from "@tanstack/react-query";
import {
  Outlet,
  useNavigate,
  useParams,
  useRouterState,
} from "@tanstack/react-router";
import { useEffect, useId, type CSSProperties, type ReactNode } from "react";

import { ApiError } from "../api/client.ts";
import { useUserId } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { ChannelSidebar } from "../components/ChannelSidebar.tsx";
import { InServer } from "../people/InServer.tsx";
import { DmSidebar } from "../components/DmSidebar.tsx";
import { useGonePlace } from "../components/gonePlace.ts";
import { MenuIcon } from "../components/Icons.tsx";
import { NoAccess } from "../components/NoAccess.tsx";
import { preloadPartsWhenIdle } from "../components/lazyPart.tsx";
import { InboxPanel } from "../components/InboxPanel.tsx";
import { toggleInbox } from "../components/inboxView.ts";
import { QuickSwitcher, ShortcutSheet } from "../components/QuickSwitcher.tsx";
import { RequireUser } from "../components/RequireUser.tsx";
import { ServerRail } from "../components/ServerRail.tsx";
import { ChannelListToggle, SidebarEdge } from "../components/SidebarEdge.tsx";
import {
  useFittedWidths,
  useSidebarWidthVariables,
} from "../components/sidebarWidths.ts";
import { SidebarPlaceholder } from "../components/SidebarPlaceholder.tsx";
import { useSidebarLayout } from "../components/sidebarLayout.ts";
import { UserPanel } from "../components/UserPanel.tsx";
import {
  NAVIGATION_DRAWER_MAX_WIDTH,
  WorkspaceDrawer,
} from "../components/WorkspaceNavigation.tsx";
import { useEdgeSwipe } from "../components/edgeSwipe.ts";
import { tileInitials, tileTint } from "../components/initials.ts";
import { ServerIconFace } from "../components/ServerIcon.tsx";
import { useNavigationDrawer } from "../components/navigationDrawer.ts";
import { notify } from "../components/toasts.ts";
import { useMediaQuery } from "../components/useMediaQuery.ts";
import { useShellShortcuts } from "../components/useShellShortcuts.ts";
import { useDirectoryStatus } from "../discover/queries.ts";
import { useDms } from "../dms/queries.ts";
import { offerDesktopApp } from "../pwa/desktopApp.ts";
import { useInstallation } from "../pwa/install.ts";
import { useMuteClock } from "../messages/notificationSettings.ts";
import { useReadState, useReadingChannel } from "../messages/readState.ts";
import { unreadMark } from "../messages/unreadIndicators.ts";
import { listSettled } from "../saved/copy.ts";
import { forgetServer, useOpenServer, useServers } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { BlockedServerNotice } from "../servers/BlockedServerNotice.tsx";
import { JoinsPauseBanner } from "../servers/JoinsPause.tsx";
import { PreviewBanner } from "../servers/PreviewBanner.tsx";
import { JoinStepHost } from "../servers/JoinStepHost.tsx";
import { RulesBanner } from "../servers/Rules.tsx";
import { useSuggestedAccent } from "../theme/serverAccent.ts";
import { SettingsSidebar } from "./UserSettingsPage.tsx";
import {
  ServerSettingsSidebar,
  useServerSettingsPages,
} from "./ServerSettingsNav.tsx";
import { OperatorSidebar } from "../operator/OperatorSidebar.tsx";
import { DiscoverSidebar } from "./DiscoverPage.tsx";
import { OWN_REQUESTS_PATH } from "../messages/notify.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import {
  closeSwitcher,
  openSwitcher,
  useSwitcherOpen,
} from "../components/switcherOpen.ts";
import {
  closeShortcutSheet,
  openShortcutSheet,
  useShortcutSheetOpen,
} from "../components/shortcutSheetOpen.ts";
import { useListedChannelId } from "../forums/queries.ts";

// After the first screen has settled, so it does not land among the start's
// own notices; not on the page it would lead to.
const DESKTOP_OFFER_DELAY_MS = 3000;

function useDesktopAppOffer(pathname: string) {
  const navigate = useNavigate();
  const platform = useInstallation((state) => state.desktop);
  const onAppSettings = pathname === "/settings/app";
  useEffect(() => {
    if (!platform || onAppSettings) return;
    const timer = setTimeout(
      () =>
        offerDesktopApp(
          platform,
          () =>
            void navigate({ to: "/settings/$area", params: { area: "app" } }),
        ),
      DESKTOP_OFFER_DELAY_MS,
    );
    return () => clearTimeout(timer);
  }, [platform, onAppSettings, navigate]);
}

/** `main` takes the place of the routed page: an address there is none for. */
export function WorkspaceLayout({ main }: { main?: ReactNode }) {
  return (
    <RequireUser>
      {main ? <PlainWorkspace main={main} /> : <Workspace />}
    </RequireUser>
  );
}

function Workspace() {
  const t = useT(shell);
  const { serverId, channelId } = useParams({ strict: false });
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const onDms = pathname === "/d" || pathname.startsWith("/d/");
  const onSettings =
    pathname === "/settings" || pathname.startsWith("/settings/");
  // Only for an operator: everyone else sees "not found" in the plain frame.
  const operator = useSession((state) => state.operator);
  const onOperator =
    operator && (pathname === "/operator" || pathname.startsWith("/operator/"));
  // Only while the directory is on: otherwise the page is "not found".
  const { data: directory } = useDirectoryStatus();
  const onDiscover = pathname === "/discover" && directory?.enabled === true;
  const onOwnRequests = pathname === OWN_REQUESTS_PATH;
  // Voice room and settings load in the background once the first screen is
  // up, so a click does not wait for them and a deploy cannot take them away.
  const client = useQueryClient();
  useEffect(() => preloadPartsWhenIdle(client), [client]);
  useDesktopAppOffer(pathname);

  if (serverId)
    return <SelectedServer serverId={serverId} channelId={channelId} />;
  if (onDms) return <SelectedDms channelId={channelId} />;
  if (onSettings)
    return (
      <WorkspaceFrame
        place={t("place.settings")}
        sidebar={<SettingsSidebar />}
      />
    );
  if (onOperator)
    return (
      <WorkspaceFrame
        place={t("place.operator")}
        sidebar={<OperatorSidebar />}
      />
    );
  if (onDiscover)
    return (
      <WorkspaceFrame
        place={t("place.discover")}
        sidebar={<DiscoverSidebar />}
      />
    );
  // One's own requests stand beside the directory while there is one.
  if (onOwnRequests && directory?.enabled)
    return (
      <WorkspaceFrame
        place={t("place.joinRequests")}
        sidebar={<DiscoverSidebar />}
      />
    );
  return (
    <PlainWorkspace
      place={onOwnRequests ? t("place.joinRequests") : undefined}
    />
  );
}

/** The rail and the account, for a page that belongs to no server. */
function PlainWorkspace({
  place = "Gelabber",
  main,
}: {
  place?: string;
  main?: ReactNode;
}) {
  const t = useT(shell);
  return (
    <WorkspaceFrame
      place={place}
      main={main}
      sidebar={
        <aside className="channel-sidebar" aria-label={t("sidebar.label")}>
          <div className="sidebar-brand">Gelabber{/* i18n-ok */}</div>
          <UserPanel />
        </aside>
      }
    />
  );
}

/** What the phone's top bar names: a server (its tile leads the drawer
 * button) or a plain label. */
type Place = string | { id: string; name: string; icon_url?: string | null };

function WorkspaceFrame({
  sidebar,
  place,
  serverId,
  dmActive = false,
  main,
  banner,
}: {
  sidebar: ReactNode;
  place: Place;
  serverId?: string;
  dmActive?: boolean;
  /** Takes the place of the routed page (a blocked server's notice). */
  main?: ReactNode;
  /** Over the page: a role preview's strip (GEL-110), a pause of joins
   * (GEL-157). */
  banner?: ReactNode;
}) {
  const t = useT(shell);
  const drawer = useNavigationDrawer();
  const navigationId = useId();
  const { channelId } = useParams({ strict: false });
  const onOverview = useRouterState({
    select: (s) => s.location.pathname === `/s/${serverId}`,
  });
  const switching = useSwitcherOpen((s) => s.open);
  const showingKeys = useShortcutSheetOpen((s) => s.open);
  // Gone with the page it was opened on, not back on the next one.
  useEffect(() => closeShortcutSheet, []);
  useShellShortcuts({
    serverId,
    channelId,
    dms: dmActive,
    onSwitcher: openSwitcher,
    onInbox: toggleInbox,
    onHelp: openShortcutSheet,
  });
  const phone = useMediaQuery(`(max-width: ${NAVIGATION_DRAWER_MAX_WIDTH}px)`);
  useSidebarWidthVariables();
  const fitted = useFittedWidths();
  const collapsed = useSidebarLayout((state) => state.collapsed);
  useEdgeSwipe({
    enabled: phone,
    open: drawer.open,
    drawerSelector: ".workspace-navigation",
    onOpen: drawer.show,
    onClose: drawer.hide,
  });
  // Phones keep every unread badge inside the closed drawer; its button
  // sums them up, with mutes and notification levels applied.
  const reading = useReadingChannel();
  const now = useMuteClock();
  const { data: readRows } = useReadState();
  const mark = unreadMark(readRows ?? [], reading, now);
  const count = mark.count > 99 ? "99+" : String(mark.count);
  const label =
    mark.count > 0
      ? mark.count > 99
        ? t("drawer.openLabelOver99")
        : t("drawer.openLabelCount", { count: mark.count })
      : mark.any
        ? t("drawer.openLabelUnread")
        : t("drawer.openLabel");
  return (
    <div className={`workspace${collapsed ? " is-nav-collapsed" : ""}`}>
      <WorkspaceDrawer
        id={navigationId}
        open={drawer.open}
        onClose={drawer.hide}
        title={t("sidebar.label")}
        breakpoint={NAVIGATION_DRAWER_MAX_WIDTH}
        className="workspace-navigation"
      >
        <ServerRail activeId={serverId} dmActive={dmActive} />
        {sidebar}
      </WorkspaceDrawer>
      <SidebarEdge
        side="channels"
        width={fitted.sidebar}
        controls={navigationId}
        hidden={collapsed}
      />
      <div className="workspace-main">
        <ChannelListToggle controls={navigationId} />
        <header className="workspace-mobile-topbar">
          <button
            type="button"
            className="workspace-navigation-trigger"
            aria-label={label}
            aria-expanded={drawer.open}
            aria-controls={navigationId}
            onClick={drawer.show}
          >
            {typeof place === "string" ? (
              <MenuIcon size={22} />
            ) : (
              <span
                className="workspace-navigation-tile"
                style={{ "--server-tile": tileTint(place.id) } as CSSProperties}
                aria-hidden="true"
              >
                <ServerIconFace
                  url={place.icon_url}
                  fallback={tileInitials(place.name)}
                />
              </span>
            )}
            {mark.count > 0 ? (
              <span className="workspace-navigation-count" aria-hidden="true">
                {count}
              </span>
            ) : mark.any ? (
              <span
                className="workspace-navigation-unread"
                aria-hidden="true"
              />
            ) : null}
          </button>
          <span className="workspace-mobile-place">
            {typeof place === "string" ? place : place.name}
          </span>
        </header>
        {banner}
        <main
          id="workspace-content"
          tabIndex={-1}
          className="workspace-content"
        >
          {main ?? <Outlet />}
        </main>
      </div>
      <QuickSwitcher
        open={switching}
        onClose={closeSwitcher}
        current={channelId ?? (onOverview ? serverId : undefined)}
      />
      <InboxPanel />
      <ShortcutSheet open={showingKeys} onClose={closeShortcutSheet} />
    </div>
  );
}

function SelectedServer({
  serverId,
  channelId,
}: {
  serverId: string;
  channelId: string | undefined;
}) {
  const t = useT(shell);
  const client = useQueryClient();
  const navigate = useNavigate();
  const userId = useUserId();
  const {
    data: server,
    error,
    isFetching,
    refetch,
  } = useOpenServer(serverId, channelId);
  const list = useServers();
  const listed = list.data?.find((row) => row.id === serverId);
  const listedId = useListedChannelId(server, channelId);
  const goneError =
    error instanceof ApiError &&
    (error.code === "not_found" || error.code === "forbidden");
  const gone = useGonePlace(
    serverId,
    goneError,
    server !== undefined || listed !== undefined,
    listSettled(list),
  );
  // Blocked by an operator: the list says so, or a read just met it.
  const blockedRead =
    error instanceof ApiError && error.code === "server_blocked";
  const blocked = blockedRead || listed?.blocked === true;
  useSuggestedAccent(
    serverId,
    goneError || blocked ? null : (server ?? listed)?.accent,
  );
  // Lifted meanwhile: the list (read again) knows first.
  const lifted = blockedRead && listed?.blocked === false;
  useEffect(() => {
    if (lifted) void refetch();
  }, [lifted, refetch]);

  useEffect(() => {
    if (gone !== "lost" || !userId) return;
    notify(translate(shell, "serverGone"));
    forgetServer(client, userId, serverId, { keepDetail: true });
    void navigate({ to: "/", replace: true }).then(() =>
      forgetServer(client, userId, serverId),
    );
  }, [gone, client, navigate, serverId, userId]);

  // A link to a server the viewer is not in: no rail entry, no name.
  if (gone === "noAccess")
    return (
      <WorkspaceFrame
        place="Gelabber"
        sidebar={
          <aside className="channel-sidebar" aria-label={t("sidebar.label")}>
            <div className="sidebar-brand">Gelabber{/* i18n-ok */}</div>
            <UserPanel />
          </aside>
        }
        main={<NoAccess />}
      />
    );
  if (goneError) return null;
  if (blocked)
    return (
      <WorkspaceFrame
        serverId={serverId}
        place={listed ?? "Gelabber"}
        sidebar={
          <aside className="channel-sidebar" aria-label={t("sidebar.label")}>
            <div className="sidebar-brand">{listed?.name ?? "Gelabber"}</div>
            <UserPanel />
          </aside>
        }
        main={<BlockedServerNotice serverId={serverId} server={listed} />}
      />
    );
  return (
    <>
      <WorkspaceFrame
        serverId={serverId}
        place={server ?? listed ?? "Gelabber"}
        banner={
          server ? (
            <>
              <PreviewBanner server={server} />
              <RulesBanner server={server} />
              <JoinsPauseBanner server={server} />
            </>
          ) : null
        }
        sidebar={
          server ? (
            <InServer server={server}>
              <ServerSidebar server={server} activeChannelId={listedId} />
            </InServer>
          ) : (
            <SidebarPlaceholder
              failure={
                error
                  ? {
                      message: t("channels.loadFailed"),
                      pending: isFetching,
                      onRetry: () => void refetch(),
                    }
                  : undefined
              }
            />
          )
        }
      />
      <JoinStepHost key={serverId} serverId={serverId} />
    </>
  );
}

/** The channels, or while the settings are open their pages. A member who
 * only has the list of members keeps the channels. */
function ServerSidebar({
  server,
  activeChannelId,
}: {
  server: ServerDetail;
  activeChannelId: string | undefined;
}) {
  const onSettings = useRouterState({
    select: (s) => s.location.pathname === `/s/${server.id}/settings`,
  });
  const pages = useServerSettingsPages(server);
  return onSettings && pages.length > 1 ? (
    <ServerSettingsSidebar server={server} />
  ) : (
    <ChannelSidebar server={server} activeChannelId={activeChannelId} />
  );
}

function SelectedDms({ channelId }: { channelId: string | undefined }) {
  const t = useT(shell);
  const { data: dms, error, isFetching, refetch } = useDms();
  return (
    <WorkspaceFrame
      dmActive
      place={t("place.dms")}
      sidebar={
        dms ? (
          <DmSidebar dms={dms} activeChannelId={channelId} />
        ) : (
          <SidebarPlaceholder
            failure={
              error
                ? {
                    message: t("dmsLoadFailed"),
                    pending: isFetching,
                    onRetry: () => void refetch(),
                  }
                : undefined
            }
          />
        )
      }
    />
  );
}
