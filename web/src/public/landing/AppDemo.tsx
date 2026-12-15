// The app in the landing page: drawn in HTML from the theme's own tokens,
// after the real one (docs/assets/readme-voice.png). Visitors use it
// (client/demo.ts); without a script it is a picture of a call. Everything
// that looks like a control is one, and the rest is hidden from assistive
// technology.

import type { ReactNode } from "react";

import {
  ChatIcon,
  CloseIcon,
  EyeIcon,
  FocusIcon,
  GearIcon,
  GridIcon,
  HangUpIcon,
  HashIcon,
  HeadsetIcon,
  HeadsetOffIcon,
  LiveIcon,
  MicIcon,
  MicOffIcon,
  SendIcon,
  SignalIcon,
  SpeakerIcon,
  TheaterIcon,
} from "../../components/Icons.tsx";
import type { LandingTexts } from "../text.ts";
import {
  CHANNEL,
  CHATS,
  LIVES,
  type PersonId,
  type StreamName,
} from "./people.ts";

const TILE: Record<PersonId, number> = {
  ...(Object.fromEntries(LIVES.map(({ id, tile }) => [id, tile])) as Record<
    (typeof LIVES)[number]["id"],
    number
  >),
  you: 2,
};

export function Avatar({ id, name }: { id: PersonId; name: string }) {
  return (
    <span className={`ga-avatar ga-tile-${TILE[id]}`} aria-hidden="true">
      {name.slice(0, 1)}
    </span>
  );
}

/** A Live: its picture as a poster, over it the canvas that plays it. */
export function LivePicture({ stream }: { stream: StreamName | "game" }) {
  return (
    <>
      <img
        src={`/images/landing/live-${stream === "game" ? "runner" : stream}.webp`}
        width={960}
        height={540}
        alt=""
        decoding="async"
      />
      <canvas data-stream={stream} aria-hidden="true" />
    </>
  );
}

function Tile({
  id,
  name,
  stream,
  watchers,
  text,
  children,
}: {
  id: PersonId;
  name: string;
  stream: StreamName | "game";
  watchers: number;
  text: LandingTexts;
  children?: ReactNode;
}) {
  return (
    <div className="ga-live" data-person={id} hidden={id === "you"}>
      <LivePicture stream={stream} />
      <button
        type="button"
        className="ga-watch"
        data-watch={id}
        aria-label={text("demo.watch", { name })}
      />
      <span className="ga-label">
        <span className="ga-tag">{text("demo.live")}</span>
        {name}
        <span className="ga-eyes">
          <EyeIcon />
          {watchers}
        </span>
      </span>
      {children}
    </div>
  );
}

function Stage({ text }: { text: LandingTexts }) {
  const views = [
    { view: "grid", label: text("demo.grid"), Icon: GridIcon },
    { view: "focus", label: text("demo.focus"), Icon: FocusIcon },
  ] as const;
  return (
    <section className="ga-pane ga-stage" data-pane="sofa" aria-label={CHANNEL}>
      <header className="ga-head">
        <SpeakerIcon className="ga-head-icon" />
        <strong>{CHANNEL}</strong>
        <span className="ga-count" data-count>
          {text("demo.count", { people: 5, lives: 4 })}
        </span>
        <span className="ga-views" role="group" aria-label={text("demo.views")}>
          {views.map(({ view, label, Icon }) => (
            <button
              key={view}
              type="button"
              data-view-button={view}
              aria-pressed={view === "grid"}
            >
              <Icon />
              {label}
            </button>
          ))}
        </span>
        <button
          type="button"
          className="ga-cinema"
          data-view-button="cinema"
          aria-pressed={false}
        >
          <TheaterIcon />
          {text("demo.cinema")}
        </button>
      </header>
      <div className="ga-lives">
        {LIVES.map(({ id, name, stream }) => (
          <Tile
            key={id}
            id={id}
            name={name}
            stream={stream}
            watchers={4}
            text={text}
          />
        ))}
        <Tile
          id="you"
          name={text("demo.you")}
          stream="game"
          watchers={4}
          text={text}
        >
          <span className="ga-jump">{text("demo.jump")}</span>
        </Tile>
      </div>
      <ul className="ga-people" aria-label={CHANNEL}>
        {LIVES.map(({ id, name }) => (
          <li key={id} data-speaker={id}>
            <Avatar id={id} name={name} />
            {name}
          </li>
        ))}
        <li data-speaker="you">
          <Avatar id="you" name={text("demo.you")} />
          {text("demo.you")}
          <MicOffIcon className="ga-muted" />
        </li>
      </ul>
      <div className="ga-left" hidden>
        <p>{text("demo.left")}</p>
        <button type="button" className="ga-primary" data-join>
          {text("demo.join")}
        </button>
      </div>
      <button type="button" className="ga-exit" data-view-button="grid">
        <CloseIcon />
        {text("demo.leaveCinema")}
      </button>
    </section>
  );
}

function Chat({
  chat,
  text,
}: {
  chat: (typeof CHATS)[number];
  text: LandingTexts;
}) {
  const channel = text(`demo.${chat.id}`);
  return (
    <section
      className="ga-pane ga-chat"
      data-pane={chat.id}
      aria-label={`#${channel}`}
      hidden
    >
      <header className="ga-head">
        <HashIcon className="ga-head-icon" />
        <strong>{channel}</strong>
      </header>
      <ol className="ga-messages" data-messages>
        <li className="ga-day">{text("demo.today")}</li>
        {chat.messages.map((message) => {
          const person = LIVES.find(({ id }) => id === message.from);
          const reactions = "reactions" in message ? message.reactions : [];
          return (
            <li key={message.text} className="ga-message">
              <Avatar id={message.from} name={person?.name ?? ""} />
              <span className="ga-by">
                <strong>{person?.name}</strong> <time>{message.at}</time>
              </span>
              <p>{text(message.text)}</p>
              {reactions.length > 0 && (
                <span className="ga-reactions">
                  {reactions.map((reaction) => {
                    const [emoji, count] = reaction.split(" ");
                    return (
                      <button
                        key={emoji}
                        type="button"
                        data-react
                        aria-pressed={false}
                        aria-label={text("demo.react", { emoji })}
                      >
                        {emoji} <b>{count}</b>
                      </button>
                    );
                  })}
                </span>
              )}
            </li>
          );
        })}
      </ol>
      <p className="ga-typing" data-typing aria-live="polite" />
      <div className="ga-composer">
        <input
          type="text"
          data-composer
          maxLength={200}
          autoComplete="off"
          placeholder={text("demo.composer", { channel })}
          aria-label={text("demo.composer", { channel })}
        />
        <button type="button" data-send aria-label={text("demo.send")}>
          <SendIcon />
        </button>
      </div>
    </section>
  );
}

function Sidebar({ text }: { text: LandingTexts }) {
  return (
    <div className="ga-side">
      <div className="ga-server">{text("demo.server")}</div>
      <div className="ga-channels">
        <h3>{text("demo.textChannels")}</h3>
        {CHATS.map(({ id }) => (
          <button
            key={id}
            type="button"
            className="ga-channel"
            data-channel-button={id}
            data-unread={id === "games" ? "" : undefined}
            aria-pressed={false}
          >
            <HashIcon />
            {text(`demo.${id}`)}
          </button>
        ))}
        <h3>{text("demo.voiceChannels")}</h3>
        <button
          type="button"
          className="ga-channel ga-voice"
          data-channel-button="sofa"
          aria-pressed
        >
          <SpeakerIcon />
          {CHANNEL}
          <span className="ga-tag">{text("demo.live")}</span>
        </button>
        <ul className="ga-members" aria-hidden="true">
          {LIVES.map(({ id, name }) => (
            <li key={id} data-speaker={id}>
              <Avatar id={id} name={name} />
              {name}
              <LiveIcon className="ga-on-air" />
            </li>
          ))}
          <li data-speaker="you">
            <Avatar id="you" name={text("demo.you")} />
            {text("demo.you")}
            <LiveIcon className="ga-on-air" data-your-live />
          </li>
        </ul>
      </div>
      <div className="ga-user" aria-hidden="true">
        <Avatar id="you" name={text("demo.you")} />
        <span>
          <strong>{text("demo.you")}</strong>
          <small>{text("demo.online")}</small>
        </span>
        <GearIcon />
      </div>
    </div>
  );
}

function CallBar({ text }: { text: LandingTexts }) {
  return (
    <div className="ga-bar">
      <SignalIcon className="ga-signal" />
      <span className="ga-where">
        <strong>{text("demo.connected")}</strong>
        <small>
          {CHANNEL} · {text("demo.server")}
        </small>
      </span>
      <span className="ga-controls">
        <button
          type="button"
          data-mute
          aria-pressed={false}
          aria-label={text("demo.mute")}
        >
          <MicIcon />
          <MicOffIcon />
        </button>
        <button
          type="button"
          data-deafen
          aria-pressed={false}
          aria-label={text("demo.deafen")}
        >
          <HeadsetIcon />
          <HeadsetOffIcon />
        </button>
        <button type="button" className="ga-go-live" data-go-live>
          <LiveIcon />
          <span>{text("demo.goLive")}</span>
          <span>{text("demo.stopLive")}</span>
        </button>
        <button type="button" className="ga-leave" data-leave>
          <HangUpIcon />
          <span>{text("demo.leave")}</span>
        </button>
      </span>
    </div>
  );
}

/** The texts client/demo.ts writes, with their gaps still open. */
function scriptTexts(text: LandingTexts): string {
  return JSON.stringify({
    count: text("demo.count", { people: "{people}", lives: "{lives}" }),
    typing: text("demo.typing", { name: "{name}" }),
    you: text("demo.you"),
    answers: [text("demo.answer1"), text("demo.answer2"), text("demo.answer3")],
  });
}

export function AppDemo({ text }: { text: LandingTexts }) {
  return (
    <div
      className="ga"
      role="group"
      aria-label={text("demo.label")}
      data-demo
      data-channel="sofa"
      data-view="grid"
      data-texts={scriptTexts(text)}
    >
      <div className="ga-rail" aria-hidden="true">
        <ChatIcon />
        <span className="ga-home">{text("demo.server").slice(0, 2)}</span>
      </div>
      <Sidebar text={text} />
      <Stage text={text} />
      {CHATS.map((chat) => (
        <Chat key={chat.id} chat={chat} text={text} />
      ))}
      <CallBar text={text} />
    </div>
  );
}
