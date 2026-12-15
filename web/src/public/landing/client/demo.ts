// The app in the landing page (AppDemo.tsx) at work: one state, shown as a
// whole by `show`. Every control changes the state and nothing else, apart
// from the chat, which grows.

import { VIEWS, type PersonId, type View } from "../people.ts";
import { clock, play, type Screen, screensIn } from "./player.ts";

type State = {
  channel: string;
  view: View;
  front: PersonId;
  joined: boolean;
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

/** Who speaks, one after another, and for how many seconds. */
const SPEAKING: readonly (readonly [PersonId, number])[] = [
  ["mira", 2.6],
  ["ada", 1.4],
  ["mira", 1.1],
  ["tom", 3.2],
  ["jonas", 2.2],
  ["ada", 1.8],
];

const MOVE = { duration: 420, easing: "cubic-bezier(0.2, 0.7, 0.1, 1)" };
const reduced = matchMedia("(prefers-reduced-motion: reduce)");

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
  const lives = all(".ga-live");
  const screens = new Map<string, Screen>(
    lives.map((live) => [live.dataset.person ?? "", screensIn(live)[0]]),
  );

  let state: State = {
    channel: "sofa",
    view: "grid",
    front: "mira",
    joined: true,
    live: false,
    muted: false,
    deafened: false,
  };

  function show() {
    root.dataset.channel = state.channel;
    root.dataset.view = state.channel === "sofa" ? state.view : "grid";
    root.toggleAttribute("data-joined", state.joined);
    root.toggleAttribute("data-live", state.live);
    root.toggleAttribute("data-muted", state.muted || state.deafened);
    root.toggleAttribute("data-deafened", state.deafened);
    for (const pane of all("[data-pane]"))
      pane.hidden = pane.dataset.pane !== state.channel;
    for (const button of all("[data-channel-button]")) {
      const open = button.dataset.channelButton === state.channel;
      button.ariaPressed = String(open);
      if (open) button.removeAttribute("data-unread");
    }
    for (const button of all("[data-view-button]"))
      button.ariaPressed = String(button.dataset.viewButton === state.view);
    for (const live of lives) {
      const person = live.dataset.person as PersonId;
      live.hidden = person === "you" && !state.live;
      const front = person === state.front;
      live.toggleAttribute("data-front", front);
      const screen = screens.get(person);
      if (screen) screen.fps = front && state.view !== "grid" ? 0 : 30;
    }
    one("[data-mute]").ariaPressed = String(state.muted || state.deafened);
    one("[data-deafen]").ariaPressed = String(state.deafened);
    one("[data-go-live]").ariaPressed = String(state.live);
    one(".ga-left").hidden = state.joined;
    const people = state.joined ? 5 : 4;
    one("[data-count]").textContent = texts.count
      .replace("{people}", String(people))
      .replace("{lives}", String(state.live ? 5 : 4));
    play();
  }

  /** Changes the state; the Lives move from their old places to the new. */
  function change(next: Partial<State>) {
    const before = new Map(
      lives.map((live) => [live, live.getBoundingClientRect()]),
    );
    state = { ...state, ...next };
    show();
    if (reduced.matches) return;
    for (const live of lives) {
      const from = before.get(live);
      const to = live.getBoundingClientRect();
      if (!to.width || !from) continue;
      live.animate(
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

  const jump = () => screens.get("you")?.stream.press?.(clock());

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
      change({ view, joined: true });
      // The pressed button went out of sight with its view.
      if (view === "cinema") one(".ga-exit").focus({ preventScroll: true });
      else if (leaves) one(".ga-cinema").focus({ preventScroll: true });
    });
  for (const button of all("[data-channel-button]"))
    button.addEventListener("click", () =>
      change({ channel: button.dataset.channelButton }),
    );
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
  one("[data-go-live]").addEventListener("click", () => {
    if (state.live)
      change({
        live: false,
        ...(state.front === "you" ? { front: "mira", view: "grid" } : {}),
      });
    else {
      change({ live: true, front: "you", view: "focus", channel: "sofa" });
      jump();
    }
  });
  one("[data-leave]").addEventListener("click", () => {
    change({
      joined: false,
      live: false,
      view: "grid",
      front: "mira",
      channel: "sofa",
    });
    one("[data-join]").focus({ preventScroll: true });
  });
  one("[data-join]").addEventListener("click", () => {
    change({ joined: true });
    one("[data-leave]").focus({ preventScroll: true });
  });

  root.addEventListener("keydown", (event) => {
    if (event.target instanceof HTMLInputElement) return;
    if (event.key === "Escape" && state.view === "cinema")
      one(".ga-exit").click();
    // A focused button keeps the space bar, unless it is your own Live.
    const playing =
      state.live && state.front === "you" && state.channel === "sofa";
    if (event.key !== " " || !playing) return;
    const button = event.target as HTMLElement;
    if (button.closest(".ga-bar, .ga-side, .ga-head") && !goneLive(button))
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
    const [person, seconds] = SPEAKING[turn++ % SPEAKING.length];
    for (const item of all("[data-speaker]"))
      item.toggleAttribute("data-speaking", item.dataset.speaker === person);
    setTimeout(speak, seconds * 1000);
  })();

  show();
}

/** Writing in a channel: your message, then someone's answer. */
function chat(root: HTMLElement, texts: Texts) {
  let answered = 0;
  const names = ["mira", "jonas", "ada"];
  for (const pane of root.querySelectorAll<HTMLElement>(".ga-chat")) {
    const list = pane.querySelector<HTMLElement>("[data-messages]");
    const input = pane.querySelector<HTMLInputElement>("[data-composer]");
    const typing = pane.querySelector<HTMLElement>("[data-typing]");
    if (!list || !input || !typing) continue;

    const write = (person: string, text: string) => {
      const avatar = root
        .querySelector(`.ga-people [data-speaker="${person}"] .ga-avatar`)
        ?.cloneNode(true);
      const message = document.createElement("li");
      message.className = "ga-message";
      const by = document.createElement("span");
      by.className = "ga-by";
      const name = document.createElement("strong");
      name.textContent =
        person === "you"
          ? texts.you
          : person.slice(0, 1).toUpperCase() + person.slice(1);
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
      const person = names[answered % names.length];
      const answer = texts.answers[answered++ % texts.answers.length];
      const name = person.slice(0, 1).toUpperCase() + person.slice(1);
      setTimeout(() => {
        typing.textContent = texts.typing.replace("{name}", name);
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
