// The people in the landing page's voice channel, what each shows, and the
// colour of their avatar (a tile of the theme, theme/model.ts). Names are
// the same in both languages.

export const LIVES = [
  { id: "mira", name: "Mira", stream: "drive", tile: 5 },
  { id: "jonas", name: "Jonas", stream: "code", tile: 6 },
  { id: "tom", name: "Tom", stream: "paint", tile: 3 },
  { id: "ada", name: "Ada", stream: "runner", tile: 8 },
] as const;

export type PersonId = (typeof LIVES)[number]["id"] | "you";
export type StreamName = (typeof LIVES)[number]["stream"];

/** The voice channel they are in. */
export const CHANNEL = "Sofa";

export const VIEWS = ["grid", "focus", "cinema"] as const;
export type View = (typeof VIEWS)[number];

/** The text channels, and who wrote what there before the visitor came. */
export const CHATS = [
  {
    id: "general",
    messages: [
      { from: "tom", at: "19:42", text: "demo.chat.general1" },
      {
        from: "mira",
        at: "19:43",
        text: "demo.chat.general2",
        reactions: ["🏁 2"],
      },
      { from: "jonas", at: "19:47", text: "demo.chat.general3" },
      {
        from: "ada",
        at: "19:48",
        text: "demo.chat.general4",
        reactions: ["🦊 3", "😂 1"],
      },
    ],
  },
  {
    id: "games",
    messages: [
      { from: "mira", at: "18:10", text: "demo.chat.games1", reactions: [] },
      {
        from: "ada",
        at: "18:12",
        text: "demo.chat.games2",
        reactions: ["👍 2"],
      },
      {
        from: "tom",
        at: "18:13",
        text: "demo.chat.games3",
        reactions: ["🎨 4"],
      },
    ],
  },
] as const;

export type ChatId = (typeof CHATS)[number]["id"];
