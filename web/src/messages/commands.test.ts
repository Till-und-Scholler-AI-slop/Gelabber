import { describe, expect, it } from "vitest";

import cases from "./commands.cases.json";
import replacements from "./replace.cases.json";
import {
  commandName,
  commandsIn,
  commandSuggestions,
  literalDraft,
  planDraft,
  replaceFirst,
  type Plan,
} from "./commands.ts";
import { parseInline, parseMessage } from "./markdown.ts";

const all = commandsIn({ gifs: true, polls: true });
const plan = (draft: string, commands = all) =>
  planDraft(draft, commands, (text) => text);

type Case = {
  draft: string;
  send?: string;
  gif?: string;
  message?: string;
  replace?: [find: string, by: string];
  react?: string;
  attached?: true;
  poll?: string;
  incomplete?: true;
  unknown?: true;
};

function planOf(entry: Case): Plan {
  const { send, gif, message, replace, react, poll, incomplete } = entry;
  if (send !== undefined) return { kind: "send", text: send };
  if (gif !== undefined) return { kind: "gif", search: gif };
  if (message !== undefined) return { kind: "message", name: message };
  if (replace) return { kind: "replace", find: replace[0], by: replace[1] };
  if (react !== undefined) return { kind: "react", emoji: react };
  if (poll !== undefined) return { kind: "poll", question: poll };
  return { kind: incomplete ? "incomplete" : "unknown" };
}

// The desktop app is held to the same cases
// (desktop/ui/src/screens/chat/commands.rs).
describe("what a draft does", () => {
  it.each(cases as Case[])("$draft", (entry) => {
    const wire = (text: string) => text;
    expect(planDraft(entry.draft, all, wire, entry.attached)).toEqual(
      planOf(entry),
    );
  });
});

it("puts names and emoji into a text command", () => {
  const wire = (text: string) =>
    text.replace("@Ada", "<@1>").replace(":smile:", "😄");
  expect(planDraft("s/@Ada/:smile:", all, wire)).toEqual({
    kind: "replace",
    find: "<@1>",
    by: "😄",
  });
  expect(planDraft("+:smile:", all, wire)).toEqual({
    kind: "react",
    emoji: "😄",
  });
});

describe("replacing the first match", () => {
  it.each(replacements)("$find in $in", ({ in: content, find, by, out }) => {
    expect(replaceFirst(content, find, by)).toBe(out);
  });
});

it("formats what is sent, with its names and emoji in place", () => {
  const wire = (text: string) =>
    text.replace("@Ada", "<@1>").replace(":smile:", "😄");
  expect(planDraft("/me winkt @Ada :smile:", all, wire)).toEqual({
    kind: "send",
    text: "*winkt <@1> 😄*",
  });
});

/** Every text of up to `length` of the `parts` in a row. */
function* texts(parts: readonly string[], length: number): Generator<string> {
  yield "";
  if (length === 0) return;
  for (const rest of texts(parts, length - 1))
    for (const part of parts) yield part + rest;
}

it.each([
  ["/spoiler", "spoiler"],
  ["/me", "em"],
])("%s formats all of any text", (command, type) => {
  const parts = ["a", " ", "\n", "*", "_", "||", "\\", "`", "> ", "- "];
  const broken: string[] = [];
  for (const text of texts([...parts, "https://a.example/", "```"], 4)) {
    const sent = plan(`${command} ${text}`);
    if (sent.kind !== "send") continue;
    const blocks = parseMessage(sent.text);
    const [block] = blocks;
    const whole =
      blocks.length === 1 &&
      (block.type === type ||
        (block.type === "paragraph" &&
          block.children.length === 1 &&
          block.children[0].type === type));
    if (!whole) broken.push(text);
  }
  expect(broken).toEqual([]);
});

it("shows the shrug with both its arms", () => {
  const { text } = plan("/shrug") as { text: string };
  expect(parseInline(text)).toEqual([{ type: "text", text: "¯\\_(ツ)_/¯" }]);
});

it("lists the commands that start with what is typed", () => {
  const names = (draft: string, commands = all) =>
    commandSuggestions(commandName(draft)!.query, commands).map(
      ({ name }) => name,
    );
  expect(names("/")).toEqual(["gif", "poll", "spoiler", "me", "shrug", "msg"]);
  expect(names("/S")).toEqual(["spoiler", "shrug"]);
  expect(names("/foo")).toEqual([]);
  expect(commandName("/home/x")).toBeNull();
  expect(commandName("/ ")).toBeNull();
  expect(commandName("a /gif")).toBeNull();
});

it("has no /gif where GIFs are off, and no /poll without polls", () => {
  const without = commandsIn({ gifs: false, polls: false });
  const names = without.map(({ name }) => name);
  expect(names).not.toContain("gif");
  expect(names).not.toContain("poll");
  expect(plan("/gif cats", without)).toEqual({ kind: "unknown" });
  expect(plan("/poll Pizza?", without)).toEqual({ kind: "unknown" });
});

it.each(["/me winkt", "/foo", "//x", "/home/x", "Hallo", "/"])(
  "takes the message %s back as a draft that sends it again",
  (text) => {
    expect(plan(literalDraft(text))).toEqual({ kind: "send", text });
  },
);

it("takes a message back as text that holds an emoji's name", () => {
  const token = "<:party:0190f7a2-0000-7000-8000-0000000000e1>";
  const wire = (text: string) => text.replace(":party:", token);
  expect(planDraft(literalDraft("+:party:"), all, wire)).toEqual({
    kind: "send",
    text: ` +${token}`,
  });
});

it.each(["s/alt/neu", "+👍"])("takes the message %s back as text", (text) => {
  const taken = plan(literalDraft(text));
  expect(taken.kind === "send" && taken.text.trim()).toBe(text);
});
