// The list of the server settings' pages: the workspace sidebar while they
// are open, and in a narrow window a screen of its own in front of them.

import { Link, useLocation } from "@tanstack/react-router";
import { useEffect, useRef } from "react";

import { useUserId } from "../auth/scope.ts";
import { ChevronIcon } from "../components/Icons.tsx";
import { Badge } from "../components/ui/Badge.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { UserPanel } from "../components/UserPanel.tsx";
import {
  useDirectoryStatus,
  useOpenJoinRequests,
} from "../discover/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { useFlagCount } from "../reports/queries.ts";
import { lastChannelsFor, useLastChannel } from "../servers/lastChannel.ts";
import type { ServerDetail } from "../servers/types.ts";
import {
  firstPage,
  PAGE_GROUPS,
  pageOfHash,
  serverSettingsHash,
  serverSettingsPages,
  type ServerSettingsPageId,
} from "./serverSettingsPages.ts";
import { serverSettingsFallback } from "./settingsClose.ts";
import { useSettingsClose } from "./SettingsClose.tsx";
import { useUnsavedPages } from "./unsavedForms.ts";
import "./settings.css";

export function useServerSettingsPages(
  server: ServerDetail,
): ServerSettingsPageId[] {
  const { data: directory } = useDirectoryStatus();
  return serverSettingsPages(server, directory?.enabled);
}

/** Requests to join and reports that wait for the viewer. */
export function useWaiting(server: ServerDetail): number {
  const requests = useOpenJoinRequests(server);
  // Read with the list on its page, like the requests.
  const flags = useFlagCount(server, false);
  return (requests ?? 0) + (flags ?? 0);
}

/** Where the settings of this server close to. */
export function useServerSettingsFallback(serverId: string): string {
  const userId = useUserId();
  const lastChannel = useLastChannel(
    (s) => lastChannelsFor(s.byUser, userId)[serverId],
  );
  return serverSettingsFallback(serverId, lastChannel);
}

export function ServerSettingsNavigation({
  server,
  list = false,
}: {
  server: ServerDetail;
  /** The narrow window's list screen: taller rows with a chevron. */
  list?: boolean;
}) {
  const t = useT(serverSettings);
  const pages = useServerSettingsPages(server);
  const waiting = useWaiting(server);
  const unsaved = useUnsavedPages((s) => s.pages);
  const hash = useLocation({ select: (l) => l.hash });
  const asked = pageOfHash(hash);
  const open = list
    ? null
    : asked && pages.includes(asked)
      ? asked
      : firstPage(pages, waiting);
  // Opened by its address, the page may lie further down the list.
  const nav = useRef<HTMLElement>(null);
  useEffect(() => {
    nav.current
      ?.querySelector('[aria-current="page"]')
      ?.scrollIntoView({ block: "nearest" });
  }, [open, pages.length]);
  return (
    <div className={list ? "settings-nav settings-nav--list" : "settings-nav"}>
      <nav ref={nav} aria-label={t("navLabel")}>
        {PAGE_GROUPS.map((group) => {
          const shown = group.pages.filter((page) => pages.includes(page));
          if (shown.length === 0) return null;
          const heading = group.id ? `server-settings-nav-${group.id}` : null;
          return (
            <div key={shown[0]} className="settings-nav-group">
              {group.id && heading ? (
                <h2 className="settings-nav-heading" id={heading}>
                  {t(`group.${group.id}`)}
                </h2>
              ) : null}
              <ul aria-labelledby={heading ?? undefined}>
                {shown.map((page) => (
                  <li key={page}>
                    <Link
                      to="/s/$serverId/settings"
                      params={{ serverId: server.id }}
                      hash={serverSettingsHash(page)}
                      state={list ? { settingsList: true } : undefined}
                      activeOptions={{ includeHash: true }}
                      aria-current={open === page ? "page" : undefined}
                      className="settings-nav-link"
                    >
                      <span>{t(`page.${page}`)}</span>
                      {page === "offen" && waiting > 0 ? (
                        <Badge tone="count">
                          {waiting > 99 ? "99+" : waiting}
                        </Badge>
                      ) : null}
                      {unsaved.includes(page) ? (
                        <>
                          <span className="sr-only">, {t("page.unsaved")}</span>
                          <span className="unsaved-dot" aria-hidden="true" />
                        </>
                      ) : null}
                      {list ? <ChevronIcon size={18} /> : null}
                    </Link>
                  </li>
                ))}
              </ul>
            </div>
          );
        })}
      </nav>
    </div>
  );
}

/** The workspace sidebar while the settings of a server are open. */
export function ServerSettingsSidebar({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const close = useSettingsClose(useServerSettingsFallback(server.id));
  return (
    <aside className="channel-sidebar settings-sidebar" aria-label={t("title")}>
      <div className="sidebar-brand settings-sidebar-head">
        <IconButton
          size="sm"
          className="settings-back"
          label={t("backToServer")}
          icon={<ChevronIcon size={18} />}
          onClick={close}
        />
        <span className="settings-sidebar-name">{server.name}</span>
      </div>
      <div className="settings-sidebar-scroll">
        <ServerSettingsNavigation server={server} />
      </div>
      <UserPanel />
    </aside>
  );
}
