// What visitors can try on the landing page after the first scene: the
// themes, on the app and the page at once (client/themes.ts), and parts that
// each show one setting at work (client/features.ts).

import type { ReactNode } from "react";

import {
  CheckIcon,
  CompassIcon,
  HashIcon,
  LinkIcon,
  LockIcon,
  MicIcon,
  MicOffIcon,
} from "../../components/Icons.tsx";
import { translateIn } from "../../i18n/catalog.ts";
import { themes as themeTexts } from "../../i18n/catalogs/themes.ts";
import type { Locale } from "../../i18n/locale.ts";
import { BUILTIN_THEMES } from "../../theme/presets.ts";
import type { LandingTexts } from "../text.ts";
import { AppDemo, Avatar, ServerPicture } from "./AppDemo.tsx";
import { ByHand } from "./ByHand.tsx";
import { PEOPLE } from "./people.ts";

function Part({
  name,
  title,
  children,
}: {
  name: string;
  title: string;
  children: ReactNode;
}) {
  return (
    <article className={`lp-part lp-part-${name}`}>
      <h3>{title}</h3>
      <div className="lp-try">{children}</div>
    </article>
  );
}

export function Themes({
  locale,
  text,
}: {
  locale: Locale;
  text: LandingTexts;
}) {
  const nameOf = ({ id, name }: (typeof BUILTIN_THEMES)[number]) =>
    id === "dark" || id === "light"
      ? translateIn(locale, themeTexts, `preset.${id}`)
      : name;
  return (
    <section className="lp-themes" id="features">
      <h2>{text("themes.title")}</h2>
      <div className="lp-themes-try">
        <AppDemo text={text} label={text("themes.app")} start="pictures" />
        <div
          className="lp-swatches"
          role="group"
          aria-label={text("themes.label")}
        >
          {BUILTIN_THEMES.map((theme) => (
            <button
              key={theme.id}
              type="button"
              className="lp-swatch"
              data-theme={theme.id}
              data-theme-button={theme.id}
              aria-pressed={false}
              aria-label={text("themes.pick", { name: nameOf(theme) })}
            >
              <span className="lp-swatch-app" aria-hidden="true">
                <i />
                <i />
                <i />
              </span>
              {nameOf(theme)}
            </button>
          ))}
        </div>
      </div>
    </section>
  );
}

function PushToTalk({ text }: { text: LandingTexts }) {
  return (
    <Part name="ptt" title={text("ptt.title")}>
      <button type="button" className="lp-key" data-ptt aria-pressed={false}>
        {/* i18n-ok */}V
      </button>
      <span className="lp-ptt-state">
        <MicOffIcon size={20} />
        <MicIcon size={20} />
        <span>
          <ByHand mouse={text("ptt.hold")} touch={text("ptt.holdTouch")} />
        </span>
        <span>{text("ptt.open")}</span>
      </span>
      <canvas className="lp-voice" data-voice="ptt" aria-hidden="true" />
    </Part>
  );
}

function Noise({ text }: { text: LandingTexts }) {
  return (
    <Part name="noise" title={text("noise.title")}>
      <canvas className="lp-voice" data-voice="noise" aria-hidden="true" />
      <button
        type="button"
        className="lp-switch"
        role="switch"
        aria-checked={false}
        data-noise
      >
        <i aria-hidden="true" />
        {text("noise.toggle")}
      </button>
    </Part>
  );
}

function Volume({ text }: { text: LandingTexts }) {
  const people = [
    { id: "tom", value: 160 },
    { id: "mira", value: 100 },
    { id: "kai", value: 70 },
    { id: "noor", value: 125 },
  ] as const;
  return (
    <Part name="volume" title={text("volume.title")}>
      <ul className="lp-volumes">
        {people.map(({ id, value }) => (
          <li key={id}>
            <Avatar id={id} />
            <span>{PEOPLE[id].name}</span>
            <input
              type="range"
              min={0}
              max={200}
              step={5}
              defaultValue={value}
              data-volume
              aria-label={text("volume.of", { name: PEOPLE[id].name })}
            />
            <output>{value} %</output>
          </li>
        ))}
      </ul>
    </Part>
  );
}

const CHANNELS = [
  { id: "rules", from: 0 },
  { id: "chat", from: 0 },
  { id: "planning", from: 1 },
  { id: "recordings", from: 1 },
  { id: "notes", from: 2 },
] as const;
const ROLES = ["guest", "team", "owner"] as const;

function Access({ text }: { text: LandingTexts }) {
  return (
    <Part name="access" title={text("access.title")}>
      <div
        className="lp-choice"
        role="group"
        aria-label={text("access.as")}
        data-roles
      >
        {ROLES.map((role, rank) => (
          <button
            key={role}
            type="button"
            data-rank={rank}
            aria-pressed={rank === 0}
          >
            {text(`access.${role}`)}
          </button>
        ))}
      </div>
      <ul className="lp-channels">
        {CHANNELS.map(({ id, from }) => (
          <li key={id} data-from={from} data-hidden={from > 0 ? "" : undefined}>
            {from > 0 ? <LockIcon /> : <HashIcon />}
            {text(`access.${id}`)}
          </li>
        ))}
      </ul>
    </Part>
  );
}

function ServerKind({ text }: { text: LandingTexts }) {
  return (
    <Part name="server" title={text("server.title")}>
      <div
        className="lp-choice"
        role="group"
        aria-label={text("server.who")}
        data-kinds
      >
        <button type="button" data-kind="public" aria-pressed>
          {text("server.public")}
        </button>
        <button type="button" data-kind="invited" aria-pressed={false}>
          {text("server.invited")}
        </button>
      </div>
      <div className="lp-card" data-kind="public">
        <ServerPicture id="night" />
        <strong>{text("demo.night")}</strong>
        <span className="lp-card-public">
          <CompassIcon />
          {text("server.listed")}
        </span>
        <span className="lp-card-invited">
          <LinkIcon />
          {text("server.unlisted")}
        </span>
        <button type="button" className="lp-card-act lp-card-public" data-join>
          <span>{text("server.join")}</span>
          <span hidden>
            <CheckIcon />
            {text("server.joined")}
          </span>
        </button>
        <span className="lp-card-act lp-card-invited" aria-hidden="true">
          {/* i18n-ok */}gelabber.com/invite/…
        </span>
      </div>
    </Part>
  );
}

export function Features({ text }: { text: LandingTexts }) {
  return (
    <section className="lp-features">
      <h2>{text("features.title")}</h2>
      <div className="lp-parts">
        <PushToTalk text={text} />
        <Noise text={text} />
        <Volume text={text} />
        <Access text={text} />
        <ServerKind text={text} />
      </div>
    </section>
  );
}
