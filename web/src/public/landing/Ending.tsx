// The end of the landing page: the voice channel from its first scene, whose
// Lives gather with the scroll (client/passing.ts) around a free place. It
// is the visitor's, on gelabber.com. Then the downloads.

import {
  ARCH_INSTALL_COMMAND,
  LINUX_TARBALL_URL,
  WINDOWS_SETUP_URL,
} from "../../pwa/desktopRelease.ts";
import type { LandingTexts } from "../text.ts";
import { Avatar, LivePicture } from "./AppDemo.tsx";
import { HOSTED } from "./facts.ts";
import { PEOPLE } from "./people.ts";

const AROUND = ["mira", "jonas", "tom", "ada"] as const;

export function Ending({ text }: { text: LandingTexts }) {
  return (
    <section className="lp-ending">
      <div className="lp-room" data-gather>
        {AROUND.map((id) => (
          <div key={id} className={`lp-room-${id}`} aria-hidden="true">
            <LivePicture stream={PEOPLE[id].stream} />
            <span>
              <Avatar id={id} />
              {PEOPLE[id].name}
            </span>
          </div>
        ))}
        <div className="lp-place-free">
          <h2>{text("ending.title")}</h2>
          <p>{text("ending.body")}</p>
          <div className="lp-place-actions">
            <a className="lp-button lp-button-accent" href={HOSTED.signUp}>
              {text("ending.signUp")}
            </a>
            <a className="lp-button" href={HOSTED.signIn}>
              {text("nav.signIn")}
            </a>
          </div>
        </div>
      </div>
      <div className="lp-get" id="download">
        <h2>{text("download.title")}</h2>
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
      </div>
    </section>
  );
}
