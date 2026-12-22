// `/settings` and `/settings/$area`: personal settings inside the workspace.
// The sidebar lists the areas; on phones `/settings` is that list and each
// area a screen of its own with a way back.

import {
  Link,
  Navigate,
  useCanGoBack,
  useLocation,
  useNavigate,
  useParams,
  useRouter,
} from "@tanstack/react-router";
import { useEffect, useMemo, useRef } from "react";

import { useUserId } from "../auth/scope.ts";
import { ChevronIcon } from "../components/Icons.tsx";
import { ScopeTag } from "../components/SettingsGroup.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import { useMediaQuery } from "../components/useMediaQuery.ts";
import { UserPanel } from "../components/UserPanel.tsx";
import { useFeedbackStatus } from "../feedback/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { usePlaceTitle } from "../messages/unreadIndicators.ts";
import {
  DEFAULT_SETTINGS_AREA,
  isSettingsArea,
  SETTINGS_GROUPS,
  SETTINGS_LIST_QUERY,
  settingsArea,
  visibleSettingsAreas,
} from "./settingsAreas.ts";
import { rememberSettingsArea } from "./lastSettingsArea.ts";
import { SettingsAreaPart } from "./settingsAreaPart.ts";
import { SettingsCloseButton } from "./SettingsClose.tsx";
import { WantedSection } from "./settingsSection.ts";
import "./settings.css";

/** The areas, grouped "Konto" and "App". `list` draws them as the phone's
 * list screen: taller rows with a chevron. */
function SettingsNavigation({ list = false }: { list?: boolean }) {
  const t = useT(settings);
  const feedback = useFeedbackStatus().data;
  const areas = visibleSettingsAreas(feedback?.enabled === true);
  const unread = feedback?.enabled === true && feedback.unread > 0;
  return (
    <nav
      className={list ? "settings-nav settings-nav--list" : "settings-nav"}
      aria-label={t("nav.label")}
    >
      {SETTINGS_GROUPS.map((group) => (
        <div key={group.id} className="settings-nav-group">
          <h2 className="settings-nav-heading" id={`settings-nav-${group.id}`}>
            {t(`group.${group.id}`)}
          </h2>
          <ul aria-labelledby={`settings-nav-${group.id}`}>
            {areas
              .filter((area) => area.group === group.id)
              .map((area) => (
                <li key={area.id}>
                  <Link
                    to="/settings/$area"
                    params={{ area: area.id }}
                    state={list ? { settingsList: true } : undefined}
                    className="settings-nav-link"
                  >
                    <span>{t(`area.${area.id}.label`)}</span>
                    {area.id === "feedback" && unread ? (
                      <>
                        <span className="sr-only">
                          {", "}
                          {t("area.feedback.unread")}
                        </span>
                        <span className="unread-dot" aria-hidden="true" />
                      </>
                    ) : null}
                    {list ? <ChevronIcon size={18} /> : null}
                  </Link>
                </li>
              ))}
          </ul>
        </div>
      ))}
    </nav>
  );
}

/** The workspace sidebar while settings are open. */
export function SettingsSidebar() {
  const t = useT(settings);
  return (
    <aside
      className="channel-sidebar settings-sidebar"
      aria-label={t("sidebar.label")}
    >
      <div className="sidebar-brand">{t("title")}</div>
      <div className="settings-sidebar-scroll">
        <SettingsNavigation />
      </div>
      <UserPanel />
    </aside>
  );
}

/** `/settings` on a phone: the list of areas. Wider screens go on to the
 * default area, whose sidebar already is this list. */
export function SettingsListPage() {
  const listFirst = useMediaQuery(SETTINGS_LIST_QUERY);
  const t = useT(settings);
  usePlaceTitle(t("title"));
  if (!listFirst)
    return (
      <Navigate
        to="/settings/$area"
        params={{ area: DEFAULT_SETTINGS_AREA }}
        replace
      />
    );
  return (
    <div className="settings-screen">
      <header className="lr-channel-header settings-header">
        <h1>{t("title")}</h1>
        <SettingsCloseButton fallback="/" />
      </header>
      <div className="settings-scroll">
        <SettingsNavigation list />
      </div>
    </div>
  );
}

function BackToList() {
  const router = useRouter();
  const canGoBack = useCanGoBack();
  const fromList = useLocation({ select: (l) => l.state.settingsList });
  const navigate = useNavigate();
  const t = useT(settings);
  return (
    <IconButton
      className="settings-back"
      label={t("backLabel")}
      icon={<ChevronIcon size={20} />}
      onClick={() => {
        // Opened from the list: going back keeps the history as it was.
        if (fromList && canGoBack) router.history.back();
        else void navigate({ to: "/settings" });
      }}
    />
  );
}

export function UserSettingsPage() {
  const { area } = useParams({ from: "/workspace/settings/$area" });
  // The route only matches known areas.
  const current = isSettingsArea(area) ? area : DEFAULT_SETTINGS_AREA;
  const info = settingsArea(current);
  const t = useT(settings);
  usePlaceTitle(t("title"));
  const listFirst = useMediaQuery(SETTINGS_LIST_QUERY);
  const heading = useRef<HTMLHeadingElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const section = useLocation({ select: (l) => l.hash });
  const asked = useLocation({ select: (l) => l.state.sectionAsked });
  const wanted = useMemo(() => ({ section, asked }), [section, asked]);
  const userId = useUserId();
  useEffect(() => {
    if (userId) rememberSettingsArea(userId, current);
  }, [userId, current]);

  // A new area is a new page: start at its top, and move focus to its
  // heading so screen readers say where they are now.
  useEffect(() => {
    scroller.current?.scrollTo({ top: 0 });
    heading.current?.focus({ preventScroll: true });
  }, [current]);

  return (
    <div className="settings-screen">
      <header className="lr-channel-header settings-header">
        {listFirst ? <BackToList /> : null}
        {/* Beside the sidebar, its title already names the page. */}
        <h1 className={listFirst ? undefined : "sr-only"}>{t("title")}</h1>
        <SettingsCloseButton fallback="/" />
      </header>
      <div ref={scroller} className="settings-scroll">
        <section
          className={`settings-area settings-area--${current}`}
          aria-labelledby="settings-area-heading"
        >
          <header className="settings-area-heading">
            <div className="settings-area-title">
              <h2 id="settings-area-heading" ref={heading} tabIndex={-1}>
                {t(`area.${current}.label`)}
              </h2>
              {"scope" in info ? <ScopeTag scope={info.scope} /> : null}
            </div>
            <p>{t(`area.${current}.description`)}</p>
          </header>
          <WantedSection.Provider value={wanted}>
            <SettingsAreaPart.Component
              area={current}
              fallback={<SkeletonRows count={4} />}
            />
          </WantedSection.Provider>
        </section>
      </div>
    </div>
  );
}
