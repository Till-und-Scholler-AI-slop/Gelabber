// The app in the landing page: drawn in HTML from the theme's own tokens,
// after the real one (docs/assets/readme-voice.png). Visitors use it
// (client/demo.ts); without a script it is a picture of a call. Everything
// that looks like a control is one, and the rest is hidden from assistive
// technology. The page has it twice, each opened at another channel.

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
  MenuIcon,
  MicIcon,
  MicOffIcon,
  SendIcon,
  SignalIcon,
  SpeakerIcon,
  TheaterIcon,
} from "../../components/Icons.tsx";
import type { LandingTexts } from "../text.ts";
import { ByHand } from "./ByHand.tsx";
import {
  type ChatId,
  PEOPLE,
  type PersonId,
  pictureOf,
  type RoomId,
  SERVERS,
  type Server,
  type StreamName,
} from "./people.ts";

/** Whether an element belongs to the channel the page shows at first. */
type Start = ChatId | RoomId;

const SEAT: RoomId = "sofa";

const nameOf = (id: PersonId, text: LandingTexts) =>
  id === "you" ? text("demo.you") : PEOPLE[id].name;

const streamOf = (id: PersonId): StreamName | "game" | null =>
  id === "you" ? "game" : PEOPLE[id].stream;

export function Avatar({ id }: { id: PersonId }) {
  return (
    <img
      className="ga-avatar"
      data-of={id}
      src={pictureOf(id)}
      width={96}
      height={96}
      alt=""
    />
  );
}

export function ServerPicture({ id }: { id: Server["id"] }) {
  return (
    <img
      className="ga-server-picture"
      src={pictureOf(id)}
      width={96}
      height={96}
      alt=""
    />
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

function Live({
  id,
  watchers,
  text,
  children,
}: {
  id: PersonId;
  watchers: number;
  text: LandingTexts;
  children?: ReactNode;
}) {
  const name = nameOf(id, text);
  return (
    <div className="ga-tile ga-live" data-live-of={id} hidden={id === "you"}>
      <LivePicture stream={streamOf(id) ?? "game"} />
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
          <span data-watchers>{watchers}</span>
        </span>
      </span>
      {children}
    </div>
  );
}

/** Someone who is in the room without a picture. */
function Person({ id, text }: { id: PersonId; text: LandingTexts }) {
  return (
    <div
      className="ga-tile ga-person"
      data-person-of={id}
      data-speaker={id}
      hidden={id === "you"}
    >
      <Avatar id={id} />
      <span>
        {nameOf(id, text)}
        {id === "you" && <MicOffIcon className="ga-muted" />}
      </span>
    </div>
  );
}

function Stage({
  server,
  start,
  text,
}: {
  server: Server;
  start: Start;
  text: LandingTexts;
}) {
  const { room } = server;
  const lives = room.people.filter((id) => PEOPLE[id].stream);
  const others = room.people.filter((id) => !PEOPLE[id].stream);
  const seated = room.id === SEAT;
  const people = room.people.length + (seated ? 1 : 0);
  const views = [
    { view: "grid", label: text("demo.grid"), Icon: GridIcon },
    { view: "focus", label: text("demo.focus"), Icon: FocusIcon },
  ] as const;
  return (
    <section
      className="ga-pane ga-stage"
      data-pane={room.id}
      data-room={room.name}
      data-of-server={server.id}
      aria-label={room.name}
      hidden={start !== room.id}
    >
      <header className="ga-head">
        <SpeakerIcon className="ga-head-icon" />
        <strong>{room.name}</strong>
        <span className="ga-count" data-count>
          {text("demo.count", { people, lives: lives.length })}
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
      <div className="ga-tiles" data-tiles={room.people.length}>
        {lives.map((id) => (
          <Live key={id} id={id} watchers={people - 1} text={text} />
        ))}
        <Live id="you" watchers={people - 1} text={text}>
          <span className="ga-jump">
            <ByHand mouse={text("demo.jump")} touch={text("demo.jumpTouch")} />
          </span>
        </Live>
        {others.map((id) => (
          <Person key={id} id={id} text={text} />
        ))}
        {others.length > 0 && <Person id="you" text={text} />}
      </div>
      <div className="ga-foot">
        {others.length === 0 && (
          <ul className="ga-people" aria-label={room.name}>
            {[...room.people, "you" as const].map((id) => (
              <li key={id} data-speaker={id}>
                <Avatar id={id} />
                {nameOf(id, text)}
                {id === "you" && <MicOffIcon className="ga-muted" />}
              </li>
            ))}
          </ul>
        )}
        <button
          type="button"
          className="ga-primary"
          data-join={room.id}
          hidden={seated}
        >
          {text("demo.join", { room: room.name })}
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
  server,
  chat,
  start,
  text,
}: {
  server: Server;
  chat: Server["chats"][number];
  start: Start;
  text: LandingTexts;
}) {
  const channel = text(`demo.${chat.id}`);
  return (
    <section
      className="ga-pane ga-chat"
      data-pane={chat.id}
      data-of-server={server.id}
      data-answering={server.room.people.join(" ")}
      aria-label={`#${channel}`}
      hidden={start !== chat.id}
    >
      <header className="ga-head">
        <HashIcon className="ga-head-icon" />
        <strong>{channel}</strong>
      </header>
      <ol className="ga-messages" data-messages>
        <li className="ga-day">{text("demo.today")}</li>
        {chat.messages.map((message) => (
          <li key={message.text} className="ga-message">
            <Avatar id={message.from} />
            <span className="ga-by">
              <strong>{nameOf(message.from, text)}</strong>{" "}
              <time>{message.at}</time>
            </span>
            <p>{text(message.text)}</p>
            {message.picture && (
              <img
                className="ga-sent"
                src={`/images/landing/live-${message.picture}.webp`}
                width={960}
                height={540}
                alt=""
                decoding="async"
              />
            )}
            {message.reactions && (
              <span className="ga-reactions">
                {message.reactions.map(([emoji, count]) => (
                  <button
                    key={emoji}
                    type="button"
                    data-react
                    aria-pressed={false}
                    aria-label={text("demo.react", { emoji })}
                  >
                    {emoji} <b>{count}</b>
                  </button>
                ))}
              </span>
            )}
          </li>
        ))}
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

function Rail({ open, text }: { open: Server; text: LandingTexts }) {
  return (
    <div className="ga-rail">
      <ChatIcon />
      {SERVERS.map((server) => (
        <button
          key={server.id}
          type="button"
          className="ga-home"
          data-server-button={server.id}
          data-unread={server !== open || undefined}
          aria-pressed={server === open}
          aria-label={text(`demo.${server.id}`)}
        >
          <ServerPicture id={server.id} />
        </button>
      ))}
    </div>
  );
}

function Channels({
  server,
  start,
  hidden,
  text,
}: {
  server: Server;
  start: Start;
  hidden: boolean;
  text: LandingTexts;
}) {
  const { room, chats } = server;
  return (
    <div className="ga-on-server" data-channels-of={server.id} hidden={hidden}>
      <div className="ga-server">{text(`demo.${server.id}`)}</div>
      <div className="ga-channels">
        <h3>{text("demo.textChannels")}</h3>
        {chats.map(({ id, unread }) => (
          <button
            key={id}
            type="button"
            className="ga-channel"
            data-channel-button={id}
            data-unread={unread || undefined}
            aria-pressed={start === id}
          >
            <HashIcon />
            {text(`demo.${id}`)}
          </button>
        ))}
        <h3>{text("demo.voiceChannels")}</h3>
        <button
          type="button"
          className="ga-channel ga-voice"
          data-channel-button={room.id}
          aria-pressed={start === room.id}
        >
          <SpeakerIcon />
          {room.name}
          <span className="ga-tag">{text("demo.live")}</span>
        </button>
        <ul className="ga-members" aria-hidden="true" data-members={room.id}>
          {[...room.people, "you" as const].map((id) => (
            <li
              key={id}
              data-speaker={id}
              hidden={id === "you" && room.id !== SEAT}
            >
              <Avatar id={id} />
              {nameOf(id, text)}
              {streamOf(id) && (
                <LiveIcon
                  className="ga-on-air"
                  data-your-live={id === "you" || undefined}
                />
              )}
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

function CallBar({ text }: { text: LandingTexts }) {
  const server = SERVERS.find(({ room }) => room.id === SEAT) ?? SERVERS[0];
  return (
    <div className="ga-bar">
      <SignalIcon className="ga-signal" />
      <span className="ga-where">
        <strong>{text("demo.connected")}</strong>
        <small data-where>
          {server.room.name} · {text(`demo.${server.id}`)}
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
    answers: [
      text("demo.answer1", { name: "{name}", room: "{room}" }),
      text("demo.answer2"),
      text("demo.answer3"),
    ],
  });
}

export function AppDemo({
  text,
  label,
  start = SEAT,
}: {
  text: LandingTexts;
  label: string;
  /** The channel it opens at. */
  start?: Start;
}) {
  const open =
    SERVERS.find(
      ({ room, chats }) =>
        room.id === start || chats.some(({ id }) => id === start),
    ) ?? SERVERS[0];
  return (
    <div
      className="ga"
      role="group"
      aria-label={label}
      data-demo
      data-channel={start}
      data-view="grid"
      data-seat={SEAT}
      data-joined
      data-texts={scriptTexts(text)}
    >
      <button
        type="button"
        className="ga-menu"
        data-menu
        aria-expanded={false}
        aria-label={text("demo.menu")}
      >
        <MenuIcon />
      </button>
      <Rail open={open} text={text} />
      <div className="ga-side">
        {SERVERS.map((server) => (
          <Channels
            key={server.id}
            server={server}
            start={start}
            hidden={server !== open}
            text={text}
          />
        ))}
        <div className="ga-user" aria-hidden="true">
          <Avatar id="you" />
          <span>
            <strong>{text("demo.you")}</strong>
            <small>{text("demo.online")}</small>
          </span>
          <GearIcon />
        </div>
      </div>
      {SERVERS.map((server) => [
        <Stage key={server.id} server={server} start={start} text={text} />,
        ...server.chats.map((chat) => (
          <Chat
            key={chat.id}
            server={server}
            chat={chat}
            start={start}
            text={text}
          />
        )),
      ])}
      <CallBar text={text} />
    </div>
  );
}
