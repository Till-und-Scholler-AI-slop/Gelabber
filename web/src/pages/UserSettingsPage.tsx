// `/settings` and `/settings/$area`: personal settings inside the workspace.
// The sidebar lists the areas under a search over every setting; on narrow
// windows `/settings` is that list and each area a screen of its own with a
// way back.

import {
  Link,
  Navigate,
  useCanGoBack,
  useLocation,
  useNavigate,
  useParams,
  useRouter,
} from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { ChevronIcon } from "../components/Icons.tsx";
import { rankEntries, settingEntries } from "../components/quickSwitch.ts";
import { Input } from "../components/ui/Input.tsx";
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
  settingsParent,
} from "./settingsAreas.ts";
import { rememberSettingsArea } from "./lastSettingsArea.ts";
import { SettingsAreaPart } from "./settingsAreaPart.ts";
import { SettingsCloseButton, useSettingsClose } from "./SettingsClose.tsx";
import type { SettingsPlace } from "./settingsSearch.ts";
import "./settings.css";
import { useWantedSetting } from "./wantedSetting.ts";

/** Results the search lists. */
const FOUND_SHOWN = 30;

/** The search and the areas, or what the search finds in their place.
 * `list` draws them as the narrow window's list screen: taller rows with a
 * chevron. */
function SettingsNavigation({ list = false }: { list?: boolean }) {
  const t = useT(settings);
  const navigate = useNavigate();
  const [query, setQuery] = useState("");
  const { area } = useParams({ strict: false });
  const feedback = useFeedbackStatus().data;
  const takesFeedback = feedback?.enabled === true;
  const unread = takesFeedback && feedback.unread > 0;
  const lit = isSettingsArea(area) ? settingsParent(area) : undefined;
  const state = list ? { settingsList: true } : undefined;
  const found = query.trim()
    ? rankEntries(settingEntries(takesFeedback), query, FOUND_SHOWN)
    : null;
  const linkTo = ({ area, section }: SettingsPlace) => ({
    to: "/settings/$area" as const,
    params: { area },
    hash: section,
    state: () =>
      section ? { ...state, sectionAsked: Date.now() } : { ...state },
  });
  return (
    <div className={list ? "settings-nav settings-nav--list" : "settings-nav"}>
      <Input
        type="search"
        className="settings-nav-search"
        aria-label={t("search.label")}
        placeholder={t("search.label")}
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape" && query) {
            event.preventDefault();
            setQuery("");
          }
          const first = found?.[0]?.target;
          if (event.key === "Enter" && first?.kind === "setting")
            void navigate(linkTo(first));
        }}
      />
      {found ? (
        <nav aria-label={t("search.results")}>
          {found.length > 0 ? (
            <ul>
              {found.map(({ id, label, detail, target }) =>
                target.kind === "setting" ? (
                  <li key={id}>
                    <Link
                      {...linkTo(target)}
                      activeOptions={{ includeHash: true }}
                      className="settings-nav-link settings-nav-found"
                    >
                      <span>
                        {label}
                        {target.section ? (
                          <small>{detail?.split(" › ").at(-1)}</small>
                        ) : null}
                      </span>
                      {list ? <ChevronIcon size={18} /> : null}
                    </Link>
                  </li>
                ) : null,
              )}
            </ul>
          ) : (
            <p role="status" className="settings-nav-nothing">
              {t("search.nothing")}
            </p>
          )}
        </nav>
      ) : (
        <nav aria-label={t("nav.label")}>
          {SETTINGS_GROUPS.map((group) => (
            <div key={group.id} className="settings-nav-group">
              <h2
                className="settings-nav-heading"
                id={`settings-nav-${group.id}`}
              >
                {t(`group.${group.id}`)}
              </h2>
              <ul aria-labelledby={`settings-nav-${group.id}`}>
                {group.areas.map((id) => (
                  <li key={id}>
                    <Link
                      to="/settings/$area"
                      params={{ area: id }}
                      state={state}
                      activeOptions={{ includeHash: false }}
                      aria-current={lit === id ? "true" : undefined}
                      className="settings-nav-link"
                    >
                      <span>{t(`area.${id}.label`)}</span>
                      {id === "app" && unread ? (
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
      )}
    </div>
  );
}

/** The workspace sidebar while settings are open. */
export function SettingsSidebar() {
  const t = useT(settings);
  const close = useSettingsClose("/");
  return (
    <aside
      className="channel-sidebar settings-sidebar"
      aria-label={t("sidebar.label")}
    >
      <div className="sidebar-brand settings-sidebar-head">
        <IconButton
          size="sm"
          className="settings-back"
          label={t("closeLabel")}
          icon={<ChevronIcon size={18} />}
          onClick={close}
        />
        {t("title")}
      </div>
      <div className="settings-sidebar-scroll">
        <SettingsNavigation />
      </div>
      <UserPanel />
    </aside>
  );
}

/** `/settings` in a narrow window: the list of areas. Wider ones go on to
 * the default area, whose sidebar already is this list. */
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
  const parent = settingsParent(current);
  const t = useT(settings);
  const name = t(`area.${current}.label`);
  usePlaceTitle(t("title"));
  const listFirst = useMediaQuery(SETTINGS_LIST_QUERY);
  const heading = useRef<HTMLHeadingElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const navigate = useNavigate();
  const setting = useLocation({ select: (l) => l.hash });
  const asked = useLocation({ select: (l) => l.state.sectionAsked });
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
  useWantedSetting(scroller, { page: current, setting, asked });

  return (
    <div className="settings-screen">
      <header className="lr-channel-header settings-header">
        {parent ? (
          <IconButton
            className="settings-back"
            label={t("backTo", { area: t(`area.${parent}.label`) })}
            icon={<ChevronIcon size={20} />}
            onClick={() =>
              void navigate({
                to: "/settings/$area",
                params: { area: parent },
              })
            }
          />
        ) : listFirst ? (
          <BackToList />
        ) : null}
        <h1 id="settings-area-heading" ref={heading} tabIndex={-1}>
          {name}
        </h1>
        <SettingsCloseButton fallback="/" />
      </header>
      <div ref={scroller} className="settings-scroll">
        <section
          className={`settings-area settings-area--${current}`}
          aria-labelledby="settings-area-heading"
        >
          <SettingsAreaPart.Component
            area={current}
            fallback={<SkeletonRows count={4} />}
          />
        </section>
      </div>
    </div>
  );
}
