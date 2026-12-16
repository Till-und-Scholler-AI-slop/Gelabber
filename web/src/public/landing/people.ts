// The two servers in the landing page's app: who is in their voice channels,
// what each person shows, and what was written before the visitor came. Names
// are the same in both languages. Every person and server has a picture,
// public/images/landing/people/<id>.svg.

import type { ChatKey } from "../text.ts";

export const PEOPLE = {
  mira: { name: "Mira", stream: "drive" },
  jonas: { name: "Jonas", stream: "code" },
  tom: { name: "Tom", stream: "paint" },
  ada: { name: "Ada", stream: "runner" },
  kai: { name: "Kai", stream: "beat" },
  lena: { name: "Lena", stream: null },
  noor: { name: "Noor", stream: null },
} as const;

export type MemberId = keyof typeof PEOPLE;
export type PersonId = MemberId | "you";
export type StreamName = NonNullable<(typeof PEOPLE)[MemberId]["stream"]>;

export const VIEWS = ["grid", "focus", "cinema"] as const;
export type View = (typeof VIEWS)[number];

type Message = {
  from: MemberId;
  at: string;
  text: ChatKey;
  /** The still picture of a stream, sent along. */
  picture?: StreamName;
  reactions?: readonly (readonly [emoji: string, count: number])[];
};
type Chat = { id: ChatId; unread?: boolean; messages: readonly Message[] };
export type ChatId = "general" | "games" | "pictures" | "tracks" | "gigs";
export type RoomId = "sofa" | "studio";
export type Server = {
  id: "living" | "night";
  room: { id: RoomId; name: string; people: readonly MemberId[] };
  chats: readonly Chat[];
};

export const SERVERS: readonly Server[] = [
  {
    id: "living",
    room: { id: "sofa", name: "Sofa", people: ["mira", "jonas", "tom", "ada"] },
    chats: [
      {
        id: "general",
        messages: [
          { from: "tom", at: "19:42", text: "demo.chat.general1" },
          {
            from: "mira",
            at: "19:43",
            text: "demo.chat.general2",
            reactions: [["🏁", 2]],
          },
          { from: "jonas", at: "19:47", text: "demo.chat.general3" },
          {
            from: "ada",
            at: "19:48",
            text: "demo.chat.general4",
            reactions: [
              ["🦊", 3],
              ["😂", 1],
            ],
          },
        ],
      },
      {
        id: "games",
        unread: true,
        messages: [
          { from: "mira", at: "18:10", text: "demo.chat.games1" },
          {
            from: "ada",
            at: "18:12",
            text: "demo.chat.games2",
            reactions: [["👍", 2]],
          },
          {
            from: "tom",
            at: "18:13",
            text: "demo.chat.games3",
            reactions: [["🎨", 4]],
          },
        ],
      },
      {
        id: "pictures",
        messages: [
          {
            from: "tom",
            at: "17:55",
            text: "demo.chat.pictures1",
            picture: "paint",
            reactions: [
              ["😍", 3],
              ["🌊", 2],
            ],
          },
          { from: "ada", at: "17:58", text: "demo.chat.pictures2" },
        ],
      },
    ],
  },
  {
    id: "night",
    room: { id: "studio", name: "Studio", people: ["kai", "lena", "noor"] },
    chats: [
      {
        id: "tracks",
        unread: true,
        messages: [
          { from: "kai", at: "22:04", text: "demo.chat.tracks1" },
          {
            from: "noor",
            at: "22:06",
            text: "demo.chat.tracks2",
            reactions: [["🎧", 1]],
          },
          {
            from: "lena",
            at: "22:09",
            text: "demo.chat.tracks3",
            reactions: [["🔥", 2]],
          },
        ],
      },
      {
        id: "gigs",
        messages: [
          {
            from: "lena",
            at: "20:31",
            text: "demo.chat.gigs1",
            reactions: [["🙌", 2]],
          },
          { from: "noor", at: "20:40", text: "demo.chat.gigs2" },
        ],
      },
    ],
  },
];

/** The picture of a person or a server. */
export const pictureOf = (id: PersonId | Server["id"]) =>
  `/images/landing/people/${id}.svg`;
