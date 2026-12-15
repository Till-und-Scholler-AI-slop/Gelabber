// The end of the landing page: a door that opens with the scroll
// (client/door.ts) onto the call, and every way in.

import {
  ARCH_INSTALL_COMMAND,
  LINUX_TARBALL_URL,
  WINDOWS_SETUP_URL,
} from "../../pwa/desktopRelease.ts";
import type { LandingTexts } from "../text.ts";
import { LivePicture } from "./AppDemo.tsx";
import { LIVES } from "./people.ts";

function Door() {
  return (
    <div className="lp-door" data-door aria-hidden="true">
      <div className="lp-door-light" />
      <div className="lp-door-room">
        {LIVES.map(({ id, stream }) => (
          <span key={id}>
            <LivePicture stream={stream} />
          </span>
        ))}
      </div>
      <div className="lp-door-leaf">
        <i />
        <i />
        <b />
      </div>
    </div>
  );
}

export function Ending({ text }: { text: LandingTexts }) {
  return (
    <section className="lp-ending" id="download">
      <Door />
      <div className="lp-ending-text">
        <h2>{text("door.title")}</h2>
        <a className="lp-button lp-button-accent" href="/register">
          {text("door.create")}
        </a>
        <h3>{text("download.title")}</h3>
        <ul className="lp-downloads">
          <li data-platform="windows">
            <a href={WINDOWS_SETUP_URL}>
              <strong>{/* i18n-ok */}Windows</strong>
              <span>{text("download.windows")}</span>
            </a>
          </li>
          <li data-platform="linux">
            <a href={LINUX_TARBALL_URL}>
              <strong>{/* i18n-ok */}Linux</strong>
              <span>{text("download.linux")}</span>
            </a>
          </li>
          <li>
            <details>
              <summary>
                <strong>{/* i18n-ok */}Arch Linux</strong>
                <span>{text("download.arch")}</span>
              </summary>
              <code>{ARCH_INSTALL_COMMAND}</code>
            </details>
          </li>
          <li>
            <a href="/login">
              <strong>{text("download.browser")}</strong>
              <span>{text("download.browserHint")}</span>
            </a>
          </li>
        </ul>
        <p className="lp-small">{text("download.unsigned")}</p>
      </div>
    </section>
  );
}
