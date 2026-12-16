// Open source, and Gelabber on the visitor's own server: a terminal plays
// the three commands of the quick start (client/terminal.ts), and once the
// containers run, a browser window beside it shows what came up. All of it
// is in the page, so without a script it reads as a finished session.

import {
  CheckIcon,
  CopyIcon,
  HashIcon,
  SpeakerIcon,
} from "../../components/Icons.tsx";
import { KEY, value } from "../keys.ts";
import { type LandingTexts, SELF_HOST_COMMANDS } from "../text.ts";
import { Avatar, LivePicture, ServerPicture } from "./AppDemo.tsx";
import { DOCKER_STATS } from "./facts.ts";
import { PEOPLE, SERVERS } from "./people.ts";

/** What `docker compose up -d` printed on its first run on the measured
 * server (facts.ts), without its times. */
const STARTED = [
  ["Network gelabber_default", "Created"],
  ['Volume "gelabber_postgres_data"', "Created"],
  ['Volume "gelabber_minio_data"', "Created"],
  ["Container gelabber-postgres-1", "Healthy"],
  ["Container gelabber-minio-1", "Healthy"],
  ["Container gelabber-coturn-1", "Started"],
  ["Container gelabber-web-1", "Started"],
  ["Container gelabber-redis-1", "Healthy"],
  ["Container gelabber-media-1", "Started"],
  ["Container gelabber-minio-init-1", "Exited"],
  ["Container gelabber-api-1", "Started"],
  ["Container gelabber-proxy-1", "Started"],
] as const;

const STATS_COMMAND =
  'docker stats --no-stream --format "table {{.Name}}\\t{{.MemUsage}}"';

/** Who works in the terminal, as its prompt and its title bar say. */
const USER = "lena@server";
const STATS_HEAD = `${"NAME".padEnd(24)}MEM USAGE / LIMIT\n`;
/** What `docker stats` gives as each container's limit: the machine's. */
const LIMIT = "7.755GiB";

/** The folder each command runs in. */
const FOLDERS = ["~/Gelabber", "~/Gelabber", "~/Gelabber/deploy/compose"];

function Prompt({ folder }: { folder: string }) {
  return (
    <span className="lp-prompt">
      <span className="lp-prompt-user">
        <b>{USER}</b>:
      </span>
      <i>{folder}</i>${" "}
    </span>
  );
}

function GitHubIcon() {
  return (
    <svg width={20} height={20} viewBox="0 0 16 16" aria-hidden="true">
      <path
        fill="currentColor"
        d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82a7.6 7.6 0 0 1 4 0c1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.01 8.01 0 0 0 16 8c0-4.42-3.58-8-8-8Z"
      />
    </svg>
  );
}

const OPEN_FACTS = ["rust", "native", "media", "licence"] as const;

export function OpenSource({ text }: { text: LandingTexts }) {
  return (
    <section className="lp-open">
      <div>
        <h2>{text("open.title")}</h2>
        <a className="lp-button lp-button-ink" href={value(KEY.sourceUrl)}>
          <GitHubIcon />
          {text("open.link")}
        </a>
      </div>
      <dl>
        {OPEN_FACTS.map((fact) => (
          <div key={fact}>
            <dt>{text(`open.${fact}`)}</dt>
            <dd>{text(`open.${fact}Body`)}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

function Terminal({ text }: { text: LandingTexts }) {
  return (
    <div className="lp-terminal">
      <div className="lp-terminal-bar">
        <span className="lp-terminal-dots" aria-hidden="true">
          <i />
          <i />
          <i />
        </span>
        <span className="lp-terminal-title">{USER}</span>
        <button type="button" className="lp-terminal-copy" data-copy>
          <CopyIcon />
          <span>{text("host.copy")}</span>
          <CheckIcon />
          <span>{text("host.copied")}</span>
        </button>
      </div>
      {/* Scrolls when the text is wider than the window. */}
      <pre tabIndex={0} aria-label={text("host.terminal")} data-screen>
        {SELF_HOST_COMMANDS.map((command, i) => (
          <span key={command} className="lp-line" data-command>
            <Prompt folder={FOLDERS[i]} />
            <kbd>{command}</kbd>
            {"\n"}
          </span>
        ))}
        <span className="lp-line" data-output>
          {"[+] Running "}
          <span data-done>{STARTED.length}</span>
          {`/${STARTED.length}\n`}
        </span>
        {STARTED.map(([name, state]) => (
          <span key={name} className="lp-line" data-output data-task>
            <span className="lp-task-mark">
              <CheckIcon />
            </span>
            {name.padEnd(32)}
            <b>{state}</b>
            {"\n"}
          </span>
        ))}
        <span className="lp-line" data-command data-memory-command hidden>
          <Prompt folder={FOLDERS[2]} />
          <kbd>{STATS_COMMAND}</kbd>
          {"\n"}
        </span>
        <span className="lp-line" data-output data-memory-output hidden>
          {STATS_HEAD}
        </span>
        {DOCKER_STATS.map(([name, memory]) => (
          <span
            key={name}
            className="lp-line"
            data-output
            data-memory-output
            hidden
          >
            {`gelabber-${name}-1`.padEnd(24)}
            {`${memory} / ${LIMIT}\n`}
          </span>
        ))}
        <span className="lp-line" data-waiting>
          <Prompt folder={FOLDERS[2]} />
          <span className="lp-cursor" aria-hidden="true" />
        </span>
      </pre>
    </div>
  );
}

/** The browser at the address the quick start ends with: the visitor's own
 * Gelabber, with its first call. */
function Result({ text }: { text: LandingTexts }) {
  const [{ id, room, chats }] = SERVERS;
  return (
    <div className="lp-result" aria-hidden="true">
      <div className="lp-result-bar">
        <i />
        <i />
        <i />
        <span>{/* i18n-ok */}localhost</span>
      </div>
      <div className="lp-result-app">
        <div className="lp-result-side">
          <strong>
            <ServerPicture id={id} />
            {text(`demo.${id}`)}
          </strong>
          {chats.map((chat) => (
            <span key={chat.id}>
              <HashIcon />
              {text(`demo.${chat.id}`)}
            </span>
          ))}
          <span className="lp-result-room">
            <SpeakerIcon />
            {room.name}
          </span>
          {room.people.map((person) => (
            <span key={person} className="lp-result-person">
              <Avatar id={person} />
              {PEOPLE[person].name}
            </span>
          ))}
        </div>
        <div className="lp-result-lives">
          {room.people.map((person) => (
            <div key={person}>
              <LivePicture stream={PEOPLE[person].stream ?? "drive"} />
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

export function Host({ text }: { text: LandingTexts }) {
  return (
    <section className="lp-host" id="host">
      <div className="lp-host-head">
        <h2>{text("host.title")}</h2>
        <p>{text("host.body")}</p>
        <a className="lp-button" href={value(KEY.guideUrl)}>
          {text("host.docs")}
        </a>
      </div>
      <div className="lp-desk" data-terminal data-up>
        <Terminal text={text} />
        <Result text={text} />
        <div className="lp-terminal-keys">
          <button type="button" className="lp-button" data-run>
            {text("host.run")}
          </button>
          <button type="button" className="lp-button" data-run-memory>
            {text("host.memory")}
          </button>
        </div>
      </div>
    </section>
  );
}
