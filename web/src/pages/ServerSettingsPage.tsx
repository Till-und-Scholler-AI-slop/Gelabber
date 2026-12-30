// `/s/$serverId/settings#server-settings-<page>`: one page of the settings of
// a server beside the list of them (ServerSettingsNav.tsx), which in a narrow
// window is a screen of its own in front. Open to every member;
// serverSettingsPages.ts says who sees which page.

import {
  Navigate,
  useCanGoBack,
  useLocation,
  useNavigate,
  useParams,
  useRouter,
} from "@tanstack/react-router";
import { useContext, useEffect, useRef, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { ChevronIcon } from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { SettingsGroup } from "../components/SettingsRows.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useMediaQuery } from "../components/useMediaQuery.ts";
import { useDirectoryStatus } from "../discover/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { FlaggedMessages } from "../reports/FlaggedMessages.tsx";
import { isFlagModerator } from "../reports/rules.ts";
import { lastChannelsFor, useLastChannel } from "../servers/lastChannel.ts";
import { can } from "../servers/permissions.ts";
import { previewDetail, startPreview } from "../servers/preview.ts";
import { useServer } from "../servers/queries.ts";
import { channelOrder } from "../servers/rows.ts";
import type { ServerDetail } from "../servers/types.ts";
import { JoinRequestQueue } from "./JoinRequests.tsx";
import { AuditLog } from "./ServerAuditLog.tsx";
import { ServerBans } from "./ServerBans.tsx";
import { BotList } from "./ServerBots.tsx";
import { ListingSettingsPanel } from "./ServerDirectory.tsx";
import { ServerEmojiList } from "./ServerEmoji.tsx";
import { ServerGreeting } from "./ServerGreeting.tsx";
import { ServerHandover } from "./ServerHandover.tsx";
import { ServerInvites } from "./ServerInvites.tsx";
import { ServerMembers } from "./ServerMembers.tsx";
import { ServerProfile } from "./ServerProfile.tsx";
import { RolesEditor } from "./ServerRoles.tsx";
import { ServerSafety } from "./ServerSafety.tsx";
import {
  ServerSettingsNavigation,
  useServerSettingsFallback,
  useServerSettingsPages,
  useWaiting,
} from "./ServerSettingsNav.tsx";
import {
  firstPage,
  pageOfHash,
  serverSettingsHash,
  type ServerSettingsPageId,
} from "./serverSettingsPages.ts";
import { StatsPanel } from "./ServerStats.tsx";
import { WebhookList } from "./ServerWebhooks.tsx";
import { SETTINGS_LIST_QUERY } from "./settingsAreas.ts";
import { SettingsCloseButton } from "./SettingsClose.tsx";
import {
  UnsavedFormsContext,
  UnsavedPageContext,
  useUnsavedForms,
  useUnsavedPages,
} from "./unsavedForms.ts";
import { useWantedSetting } from "./wantedSetting.ts";
import "./settings.css";
import "./serverSettings.css";

export function ServerSettingsPage() {
  const { serverId } = useParams({ from: "/workspace/s/$serverId/settings" });
  const { data: server, error, isFetching, refetch } = useServer(serverId);
  const t = useT(serverSettings);
  if (error && !server)
    return (
      <div className="p-6">
        <LoadError
          message={t("loadFailed")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      </div>
    );
  if (!server) return null;
  return <Settings key={server.id} server={server} />;
}

function Settings({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const pages = useServerSettingsPages(server);
  const { data: directory } = useDirectoryStatus();
  const waiting = useWaiting(server);
  const listFirst = useMediaQuery(SETTINGS_LIST_QUERY);
  // On the way to another page the address is that page's already: these
  // settings stay as they were until they are gone.
  const here = useLocation({
    select: (l) => (l.pathname.endsWith("/settings") ? l.hash : null),
  });
  const [hash, setHash] = useState(here ?? "");
  if (here !== null && here !== hash) setHash(here);
  const setting = useLocation({ select: (l) => l.state.serverSetting });
  const asked = useLocation({ select: (l) => l.state.sectionAsked });
  const heading = useRef<HTMLHeadingElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const unsaved = useUnsavedForms();
  const keptPages = useUnsavedPages((s) => s.pages);
  const fallback = useServerSettingsFallback(server.id);
  const wanted = pageOfHash(hash);
  const only = pages.length === 1 ? pages[0] : undefined;
  const page = wanted && pages.includes(wanted) ? wanted : (only ?? null);

  // Another page starts at its top, and its heading says so to screen
  // readers.
  useEffect(() => {
    scroller.current?.scrollTo({ top: 0 });
    heading.current?.focus({ preventScroll: true });
  }, [page]);
  useWantedSetting(scroller, {
    page: page ?? "",
    setting: setting ?? "",
    asked,
  });

  // Only shown once the instance said whether it runs a directory.
  if (
    wanted === "verzeichnis" &&
    server.role === "owner" &&
    directory === undefined
  )
    return null;
  if (page === null && !listFirst)
    return (
      <Navigate
        to="/s/$serverId/settings"
        params={{ serverId: server.id }}
        hash={serverSettingsHash(firstPage(pages, waiting))}
        replace
      />
    );
  return (
    <div className="settings-screen">
      <header className="lr-channel-header settings-header">
        {page !== null && listFirst && !only ? (
          <BackToList serverId={server.id} />
        ) : null}
        <h1 id="server-settings-heading" ref={heading} tabIndex={-1}>
          {page === null ? server.name : t(`page.${page}`)}
        </h1>
        <SettingsCloseButton fallback={fallback} />
      </header>
      <div ref={scroller} className="settings-scroll server-settings-scroll">
        {page === null ? (
          <ServerSettingsNavigation server={server} list />
        ) : null}
        <UnsavedFormsContext value={unsaved}>
          {/* A page left with something unsaved keeps it, out of sight. */}
          {pages
            .filter((id) => id === page || keptPages.includes(id))
            .map((id) => (
              <section
                key={id}
                hidden={id !== page}
                className={`settings-area server-settings server-settings--${id}`}
                aria-labelledby="server-settings-heading"
              >
                <UnsavedPageContext value={id}>
                  <PageContent page={id} server={server} />
                </UnsavedPageContext>
              </section>
            ))}
        </UnsavedFormsContext>
      </div>
    </div>
  );
}

function BackToList({ serverId }: { serverId: string }) {
  const t = useT(serverSettings);
  const router = useRouter();
  const canGoBack = useCanGoBack();
  const fromList = useLocation({ select: (l) => l.state.settingsList });
  const navigate = useNavigate();
  return (
    <IconButton
      className="settings-back"
      label={t("backToList")}
      icon={<ChevronIcon size={20} />}
      onClick={() => {
        // Opened from the list: going back keeps the history as it was.
        if (fromList && canGoBack) router.history.back();
        else
          void navigate({ to: "/s/$serverId/settings", params: { serverId } });
      }}
    />
  );
}

function PageContent({
  page,
  server,
}: {
  page: ServerSettingsPageId;
  server: ServerDetail;
}) {
  const t = useT(serverSettings);
  const navigate = useNavigate();
  const { data: directory } = useDirectoryStatus();
  const open = (page: ServerSettingsPageId, setting?: string) =>
    void navigate({
      to: "/s/$serverId/settings",
      params: { serverId: server.id },
      hash: serverSettingsHash(page),
      state: setting
        ? { serverSetting: setting, sectionAsked: Date.now() }
        : undefined,
    });
  switch (page) {
    case "offen":
      return <Open server={server} />;
    case "auftritt":
      return <ServerProfile server={server} />;
    case "regeln":
      return <ServerGreeting server={server} />;
    case "emojis":
      return <ServerEmojiList server={server} emoji={server.emoji} />;
    case "mitglieder":
      return (
        <ServerMembers server={server} onManageRoles={() => open("rollen")} />
      );
    case "rollen":
      return <Roles server={server} />;
    case "einladungen":
      return <ServerInvites server={server} />;
    case "schutz":
      return <ServerSafety server={server} />;
    case "sperren":
      return <ServerBans server={server} />;
    case "protokoll":
      return <AuditLog server={server} />;
    case "verzeichnis":
      return directory?.enabled ? (
        <ListingSettingsPanel
          server={server}
          languages={directory.languages}
          onEditDescription={() => open("auftritt", "description")}
        />
      ) : (
        // Switched off by the operator (GEL-219).
        <p className="settings-hint">{t("directory.off")}</p>
      );
    case "bots":
      return (
        <>
          <div>
            <BotList server={server} onManageRoles={() => open("rollen")} />
          </div>
          <div>
            <WebhookList server={server} />
          </div>
        </>
      );
    case "statistik":
      return <StatsPanel server={server} />;
    case "weitergeben":
      return <ServerHandover server={server} />;
  }
}

/** What waits for an answer: requests to join, then reported messages. */
function Open({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  return (
    <>
      {can(server, "moderate_members") ? (
        <JoinRequestQueue server={server} />
      ) : null}
      {isFlagModerator(server) ? (
        <SettingsGroup title={t("flags.title")}>
          <FlaggedMessages server={server} />
        </SettingsGroup>
      ) : null}
    </>
  );
}

/** Roles, and "Als diese Rolle ansehen" (GEL-110). */
function Roles({ server }: { server: ServerDetail }) {
  const navigate = useNavigate();
  const unsaved = useContext(UnsavedFormsContext);
  const userId = useUserId();
  const lastChannel = useLastChannel(
    (s) => lastChannelsFor(s.byUser, userId)[server.id],
  );
  // "Beenden" of a role preview comes back to the role it showed.
  const [initial] = useState(
    useLocation({ select: (l) => l.state.rolesEditor }),
  );
  /** The preview starts in the channel the user had open, where the role
   * sees it, else in the role's first channel, else on the server's page. */
  const viewAs = async (roles: string[]) => {
    // Asked before the preview starts: it already shows a member's settings,
    // without the forms.
    if (unsaved && !(await unsaved.mayLeave())) return;
    const view = previewDetail(server, roles, userId);
    const channel =
      view.channels.find((c) => c.id === lastChannel) ?? channelOrder(view)[0];
    startPreview({ server: server.id, roles });
    void navigate(
      channel
        ? {
            to: "/s/$serverId/c/$channelId",
            params: { serverId: server.id, channelId: channel.id },
            ignoreBlocker: true,
          }
        : {
            to: "/s/$serverId",
            params: { serverId: server.id },
            ignoreBlocker: true,
          },
    );
  };
  return (
    <RolesEditor
      server={server}
      initial={initial}
      onViewAs={(roles) => void viewAs(roles)}
    />
  );
}
