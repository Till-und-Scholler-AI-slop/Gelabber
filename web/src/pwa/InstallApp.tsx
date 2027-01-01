import { ChevronIcon } from "../components/Icons.tsx";
import { SettingsFold } from "../components/SettingsRows.tsx";
import { useT } from "../i18n/catalog.ts";
import { pwa } from "../i18n/catalogs/pwa.ts";
import { DesktopApp } from "./DesktopApp.tsx";
import { DESKTOP_PLATFORM_LABEL } from "./desktopRelease.ts";
import {
  promptInstallation,
  useInstallation,
  type InstallState,
} from "./install.ts";
import "./install.css";

/** Settings › App & Hilfe: the desktop app where there is one, then the web
 * app until it is installed. */
export function InstallApp() {
  const t = useT(pwa);
  const state = useInstallation();
  if (state.installed && !state.desktop) return null;
  return (
    <div className="setting-group" data-setting="install">
      <DesktopApp />
      {state.installed ? null : (
        <SettingsFold setting="install-web" title={t("install.disclosure")}>
          <div className="pwa-install pwa-install--plain">
            <InstallSteps state={state} />
          </div>
        </SettingsFold>
      )}
    </div>
  );
}

/** The same panel behind one line, where signing in comes first. */
export function InstallDisclosure() {
  return <InstallDisclosurePanel state={useInstallation()} />;
}

export function InstallDisclosurePanel({ state }: { state: InstallState }) {
  const t = useT(pwa);
  return (
    <details className="pwa-install-disclosure">
      <summary>
        {t("install.disclosure")}
        <ChevronIcon size={14} />
      </summary>
      <InstallPanel state={state} />
    </details>
  );
}

/** Where this desktop browser keeps installing, or that it has none. */
function DesktopBrowserHint({ state }: { state: InstallState }) {
  const t = useT(pwa);
  switch (state.browser) {
    case "chromium":
      return t("desktopBrowser.chromium");
    case "safari":
      return t("desktopBrowser.safari");
    case "firefox":
      // Firefox installs web apps on Windows only (since Firefox 143).
      if (state.desktop === "windows")
        return t("desktopBrowser.firefoxWindows", {
          platform: DESKTOP_PLATFORM_LABEL.windows,
        });
      return state.desktop
        ? t("desktopBrowser.firefoxDesktopApp", {
            platform: DESKTOP_PLATFORM_LABEL[state.desktop],
          })
        : t("desktopBrowser.firefox");
    default:
      return t("desktopBrowser.where");
  }
}

export function InstallPanel({ state }: { state: InstallState }) {
  const t = useT(pwa);
  return (
    <section className="pwa-install" aria-label={t("install.label")}>
      <div className="pwa-install-heading">
        <img src="/icons/icon-192.png" alt="" width={48} height={48} />
        <div>
          <h2>{t("install.title")}</h2>
          <p>{state.mobile ? t("install.mobile") : t("install.desktop")}</p>
        </div>
      </div>
      <InstallSteps state={state} />
    </section>
  );
}

function InstallSteps({ state }: { state: InstallState }) {
  const t = useT(pwa);
  const offered = state.available || state.pending;
  return (
    <>
      {state.installed ? (
        <p role="status">{t("install.installed")}</p>
      ) : !state.secure ? (
        <p>{t("install.insecure")}</p>
      ) : (
        <>
          {offered ? (
            <button
              type="button"
              className="living-room-primary"
              disabled={state.pending}
              onClick={() => void promptInstallation()}
            >
              {state.pending ? t("install.opening") : t("install.button")}
            </button>
          ) : null}
          {state.accepted && <p role="status">{t("install.accepted")}</p>}
          {state.failed && <p role="alert">{t("install.failed")}</p>}
          {state.ios ? (
            <ol>
              <li>{t("ios.safari")}</li>
              <li>{t("ios.share")}</li>
              <li>{t("ios.add")}</li>
            </ol>
          ) : state.accepted ? null : state.mobile ? (
            <p>{offered ? t("mobile.alsoMenu") : t("mobile.menu")}</p>
          ) : offered ? null : (
            <p>
              <DesktopBrowserHint state={state} />
            </p>
          )}
          <p className="pwa-install-note">{t("install.online")}</p>
        </>
      )}
    </>
  );
}
