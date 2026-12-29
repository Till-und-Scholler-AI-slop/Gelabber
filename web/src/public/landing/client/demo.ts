// The app in the landing page (AppDemo.tsx) at work: one state, shown as a
// whole by `show`. Every control changes the state and nothing else, apart
// from the chat, which grows.

import { VIEWS, type PersonId, type View } from "../people.ts";
import { clock, play, type Screen, screensIn } from "./player.ts";

type State = {
  /** The channel on show; it belongs to one of the servers. */
  channel: string;
  view: View;
  /** Whose Live is the large one, or the first in the grid. */
  front: PersonId;
  /** The voice channel the visitor is in. */
  seat: string | null;
  live: boolean;
  muted: boolean;
  deafened: boolean;
};

type Texts = {
  count: string;
  typing: string;
  you: string;
  answers: string[];
};

/** A voice channel: its pane, its tiles, and what its Lives play. */
type Room = {
  id: string;
  pane: HTMLElement;
  tiles: HTMLElement[];
  lives: Map<PersonId, Screen>;
  first: PersonId;
};

/** Who speaks, one after another, and for how many seconds. Both voice
 * channels talk at once; the visitor hears one of them. */
const SPEAKING: readonly (readonly [PersonId[], number])[] = [
  [["mira", "kai"], 2.6],
  [["ada", "kai"], 1.4],
  [["mira", "noor"], 1.1],
  [["tom", "lena"], 3.2],
  [["jonas", "kai"], 2.2],
  [["ada", "noor"], 1.8],
];

const MOVE = { duration: 420, easing: "cubic-bezier(0.2, 0.7, 0.1, 1)" };
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const phone = matchMedia("(max-width: 759px)");

export function demo(root: HTMLElement) {
  const all = <E extends HTMLElement>(selector: string) => [
    ...root.querySelectorAll<E>(selector),
  ];
  const one = <E extends HTMLElement>(selector: string) => {
    const found = root.querySelector<E>(selector);
    if (!found) throw new Error(`landing demo: no ${selector}`);
    return found;
  };
  const texts = JSON.parse(root.dataset.texts ?? "{}") as Texts;
  const panes = all("[data-pane]");
  const rooms = panes
    .filter((pane) => pane.dataset.room)
    .map((pane): Room => {
      const lives = [
        ...pane.querySelectorAll<HTMLElement>("[data-live-of]"),
      ].map((live) => [live.dataset.liveOf as PersonId, live] as const);
      return {
        id: pane.dataset.pane ?? "",
        pane,
        tiles: [...pane.querySelectorAll<HTMLElement>(".ga-tile")],
        lives: new Map(lives.map(([id, live]) => [id, screensIn(live)[0]])),
        first: lives[0][0],
      };
    });
  const roomOf = (channel: string) => rooms.find(({ id }) => id === channel);
  const paneOf = (channel: string) =>
    panes.find((pane) => pane.dataset.pane === channel) ?? panes[0];
  const serverOf = (channel: string) => paneOf(channel).dataset.ofServer ?? "";

  let state: State = {
    channel: root.dataset.channel ?? rooms[0].id,
    view: "grid",
    front: rooms[0].first,
    seat: root.dataset.seat ?? null,
    live: false,
    muted: false,
    deafened: false,
  };
  /** The channel last open on each server. */
  const opened = new Map<string, string>();

  function showRoom(room: Room) {
    const { id, pane, tiles, lives } = room;
    const seated = state.seat === id;
    const yourLive = seated && state.live;
    for (const tile of tiles) {
      if (tile.dataset.liveOf === "you") tile.hidden = !yourLive;
      if (tile.dataset.personOf === "you") tile.hidden = !seated || yourLive;
      tile.toggleAttribute("data-front", tile.dataset.liveOf === state.front);
    }
    const shown = tiles.filter((tile) => !tile.hidden).length;
    const box = pane.querySelector<HTMLElement>(".ga-tiles");
    if (box) {
      box.dataset.tiles = String(shown);
      box.style.setProperty("--others", String(Math.max(1, shown - 1)));
    }
    for (const [person, screen] of lives)
      screen.fps = person === state.front && state.view !== "grid" ? 0 : 30;
    const others = new Set(
      tiles.map((tile) => tile.dataset.liveOf ?? tile.dataset.personOf),
    );
    others.delete("you");
    const people = others.size + (seated ? 1 : 0);
    const count = pane.querySelector("[data-count]");
    if (count)
      count.textContent = texts.count
        .replace("{people}", String(people))
        .replace("{lives}", String(lives.size - (yourLive ? 0 : 1)));
    for (const watchers of pane.querySelectorAll("[data-watchers]"))
      watchers.textContent = String(people - 1);
    const join = pane.querySelector<HTMLElement>("[data-join]");
    if (join) join.hidden = seated;
    for (const you of pane.querySelectorAll<HTMLElement>(
      '.ga-people [data-speaker="you"]',
    ))
      you.hidden = !seated;
    const member = one(`[data-members="${id}"] [data-speaker="you"]`);
    member.hidden = !seated;
  }

  function show() {
    const server = serverOf(state.channel);
    opened.set(server, state.channel);
    root.dataset.channel = state.channel;
    root.dataset.view = roomOf(state.channel) ? state.view : "grid";
    root.toggleAttribute("data-joined", state.seat !== null);
    root.toggleAttribute("data-live", state.live);
    root.toggleAttribute("data-muted", state.muted || state.deafened);
    for (const pane of panes) pane.hidden = pane !== paneOf(state.channel);
    for (const button of all("[data-channel-button]")) {
      const open = button.dataset.channelButton === state.channel;
      button.ariaPressed = String(open);
      if (open) button.removeAttribute("data-unread");
    }
    for (const channels of all("[data-channels-of]"))
      channels.hidden = channels.dataset.channelsOf !== server;
    for (const button of all("[data-server-button]")) {
      const id = button.dataset.serverButton;
      button.ariaPressed = String(id === server);
      button.toggleAttribute(
        "data-unread",
        id !== server &&
          !!root.querySelector(`[data-channels-of="${id}"] [data-unread]`),
      );
    }
    for (const button of all("[data-view-button]"))
      button.ariaPressed = String(button.dataset.viewButton === state.view);
    for (const room of rooms) showRoom(room);
    one("[data-mute]").ariaPressed = String(state.muted || state.deafened);
    one("[data-deafen]").ariaPressed = String(state.deafened);
    one("[data-go-live]").ariaPressed = String(state.live);
    if (state.seat) {
      const name = paneOf(state.seat).dataset.room;
      const home = one(
        `[data-server-button="${serverOf(state.seat)}"]`,
      ).ariaLabel;
      one("[data-where]").textContent = `${name} · ${home}`;
    }
    play();
  }

  /** Changes the state; the tiles move from their old places to the new. */
  function change(next: Partial<State>) {
    const tiles = rooms.flatMap((room) => room.tiles);
    const before = new Map(
      tiles.map((tile) => [tile, tile.getBoundingClientRect()]),
    );
    const stays = next.channel === undefined || next.channel === state.channel;
    state = { ...state, ...next };
    show();
    if (reduced.matches || !stays) return;
    for (const tile of tiles) {
      const from = before.get(tile);
      const to = tile.getBoundingClientRect();
      if (!to.width || !from) continue;
      tile.animate(
        from.width
          ? [
              {
                transformOrigin: "0 0",
                transform: `translate(${from.left - to.left}px, ${from.top - to.top}px) scale(${from.width / to.width}, ${from.height / to.height})`,
              },
              { transformOrigin: "0 0", transform: "none" },
            ]
          : [
              { opacity: 0, transform: "scale(0.94)" },
              { opacity: 1, transform: "none" },
            ],
        MOVE,
      );
    }
  }

  /** Opens a channel; a voice channel shows its grid. */
  const go = (channel: string) => {
    if (channel === state.channel) return;
    change({
      channel,
      view: "grid",
      front: roomOf(channel)?.first ?? state.front,
    });
  };
  const yourScreen = () => roomOf(state.seat ?? "")?.lives.get("you");
  const jump = () => yourScreen()?.stream.press?.(clock());
  /** A control of the channel on show. */
  const here = (selector: string) =>
    paneOf(state.channel).querySelector<HTMLElement>(selector);

  // Safari leaves a clicked button without the focus. Here it gets it as in
  // other browsers, or the space bar would scroll the page, not play.
  root.addEventListener(
    "click",
    ({ target }) =>
      (target as Element)
        .closest<HTMLElement>("button:not(:focus)")
        ?.focus({ preventScroll: true }),
    true,
  );
  for (const button of all("[data-watch]"))
    button.addEventListener("click", () => {
      const person = button.dataset.watch as PersonId;
      const large = state.view !== "grid" && state.front === person;
      // Your own Live is your game: it jumps once it is the large one.
      if (person === "you" && large) jump();
      else if (large) change({ view: "grid" });
      else
        change({
          front: person,
          view: state.view === "grid" ? "focus" : state.view,
        });
    });
  for (const button of all("[data-view-button]"))
    button.addEventListener("click", () => {
      const view = VIEWS.find((name) => name === button.dataset.viewButton);
      if (!view) return;
      const leaves = state.view === "cinema";
      change({ view });
      // The pressed button went out of sight with its view.
      if (view === "cinema") here(".ga-exit")?.focus({ preventScroll: true });
      else if (leaves) here(".ga-cinema")?.focus({ preventScroll: true });
    });
  for (const button of all("[data-channel-button]"))
    button.addEventListener("click", () => {
      go(button.dataset.channelButton ?? state.channel);
      closeDrawer();
    });
  for (const button of all("[data-server-button]"))
    button.addEventListener("click", () => {
      const server = button.dataset.serverButton ?? "";
      const first = one(`[data-channels-of="${server}"] [data-channel-button]`);
      go(opened.get(server) ?? first.dataset.channelButton ?? state.channel);
    });
  one("[data-mute]").addEventListener("click", () =>
    change(
      state.deafened
        ? { deafened: false, muted: false }
        : { muted: !state.muted },
    ),
  );
  one("[data-deafen]").addEventListener("click", () =>
    change({ deafened: !state.deafened }),
  );
  /** The state once your Live is over. You were in front in the room you sit
   * in, which a text channel may cover. */
  const offAir = (): Partial<State> => ({
    live: false,
    ...(state.front === "you"
      ? {
          front: roomOf(state.seat ?? state.channel)?.first ?? rooms[0].first,
          view: "grid",
        }
      : {}),
  });
  one("[data-go-live]").addEventListener("click", () => {
    if (state.live) change(offAir());
    else if (state.seat) {
      change({ live: true, front: "you", view: "focus", channel: state.seat });
      jump();
    }
  });
  one("[data-leave]").addEventListener("click", () => {
    const left = state.seat ?? state.channel;
    change({ ...offAir(), seat: null, view: "grid", channel: left });
    here("[data-join]")?.focus({ preventScroll: true });
  });
  for (const button of all("[data-join]"))
    button.addEventListener("click", () => {
      change({ ...offAir(), seat: button.dataset.join ?? null });
      one("[data-leave]").focus({ preventScroll: true });
    });

  // On a phone the servers and channels lie in a drawer (phone.css), as in
  // the app.
  const menu = one("[data-menu]");
  const slide = (open: boolean) => {
    root.toggleAttribute("data-drawer", open);
    menu.ariaExpanded = String(open);
    for (const part of [menu, ...panes, one(".ga-bar")]) part.inert = open;
  };
  const closeDrawer = () => {
    if (!root.hasAttribute("data-drawer")) return;
    slide(false);
    if (phone.matches) menu.focus({ preventScroll: true });
  };
  menu.addEventListener("click", () => {
    slide(true);
    one('[data-server-button][aria-pressed="true"]').focus({
      preventScroll: true,
    });
  });
  // A press beside the drawer meets its shade, which is the app's own.
  root.addEventListener("click", ({ target }) => {
    if (target === root) closeDrawer();
  });
  // Whoever tabs on out of the app leaves the drawer behind.
  root.addEventListener("focusout", ({ relatedTarget }) => {
    if (relatedTarget instanceof Node && !root.contains(relatedTarget))
      slide(false);
  });
  phone.addEventListener("change", closeDrawer);

  root.addEventListener("keydown", (event) => {
    if (event.key === "Escape") closeDrawer();
    if (event.target instanceof HTMLInputElement) return;
    if (event.key === "Escape" && state.view === "cinema")
      here(".ga-exit")?.click();
    // A focused button keeps the space bar, unless it is your own Live.
    const playing =
      state.live && state.front === "you" && state.channel === state.seat;
    if (event.key !== " " || !playing) return;
    const button = event.target as HTMLElement;
    if (
      button.closest(".ga-bar, .ga-side, .ga-rail, .ga-head") &&
      !goneLive(button)
    )
      return;
    event.preventDefault();
    if (!event.repeat) jump();
  });
  /** The button that started the Live still has the focus. */
  const goneLive = (button: HTMLElement) =>
    button.matches("[data-go-live]") && state.live;

  chat(root, texts);

  let turn = 0;
  (function speak() {
    const [people, seconds] = SPEAKING[turn++ % SPEAKING.length];
    for (const item of all("[data-speaker]"))
      item.toggleAttribute(
        "data-speaking",
        people.includes(item.dataset.speaker as PersonId),
      );
    setTimeout(speak, seconds * 1000);
  })();

  show();
}

/** Writing in a channel: your message, then someone's answer. */
function chat(root: HTMLElement, texts: Texts) {
  for (const pane of root.querySelectorAll<HTMLElement>(".ga-chat")) {
    let answered = 0;
    const people = pane.dataset.answering?.split(" ") ?? [];
    const room = root.querySelector<HTMLElement>(
      `[data-room][data-of-server="${pane.dataset.ofServer}"]`,
    )?.dataset.room;
    const nameOf = (person: string) =>
      person === "you"
        ? texts.you
        : person.slice(0, 1).toUpperCase() + person.slice(1);
    const list = pane.querySelector<HTMLElement>("[data-messages]");
    const input = pane.querySelector<HTMLInputElement>("[data-composer]");
    const typing = pane.querySelector<HTMLElement>("[data-typing]");
    if (!list || !input || !typing) continue;

    const write = (person: string, text: string) => {
      const avatar = root
        .querySelector(`.ga-members [data-speaker="${person}"] .ga-avatar`)
        ?.cloneNode(true);
      const message = document.createElement("li");
      message.className = "ga-message";
      const by = document.createElement("span");
      by.className = "ga-by";
      const name = document.createElement("strong");
      name.textContent = nameOf(person);
      const time = document.createElement("time");
      // The page's other messages carry a 24-hour time in both languages.
      time.textContent = new Date().toLocaleTimeString("de-DE", {
        hour: "2-digit",
        minute: "2-digit",
      });
      by.append(name, " ", time);
      const body = document.createElement("p");
      body.textContent = text;
      if (avatar) message.append(avatar);
      message.append(by, body);
      list.append(message);
      list.scrollTop = list.scrollHeight;
    };

    const send = () => {
      const text = input.value.trim();
      if (!text) return;
      input.value = "";
      write("you", text);
      // The first on the list is live, and the second says so.
      const person = people[(answered + 1) % people.length];
      const answer = texts.answers[answered++ % texts.answers.length]
        .replace("{name}", nameOf(people[0]))
        .replace("{room}", room ?? "");
      setTimeout(() => {
        typing.textContent = texts.typing.replace("{name}", nameOf(person));
      }, 600);
      setTimeout(() => {
        typing.textContent = "";
        write(person, answer);
      }, 2200);
    };
    input.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && !event.isComposing) send();
    });
    pane.querySelector("[data-send]")?.addEventListener("click", send);
    for (const button of pane.querySelectorAll<HTMLElement>("[data-react]"))
      button.addEventListener("click", () => {
        const on = button.ariaPressed !== "true";
        button.ariaPressed = String(on);
        const count = button.querySelector("b");
        if (count)
          count.textContent = String(Number(count.textContent) + (on ? 1 : -1));
      });
  }
}
