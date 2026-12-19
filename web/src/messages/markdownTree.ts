import type { Block, Inline, SubList } from "./markdown.ts";

/** A message's blocks as one line, the form markdown.cases.json holds. The
 * desktop app's tests write the same (`tree` in
 * desktop/ui/src/screens/chat/markdown.rs). */
export function tree(blocks: Block[]): string {
  return blocks.map(block).join(" ");
}

function block(node: Block): string {
  switch (node.type) {
    case "heading":
      return `h${node.level}[${inline(node.children)}]`;
    case "list":
      return list(
        node.start,
        node.items.map((item) =>
          [inline(item.children), ...item.lists.map(subList)].join(" "),
        ),
      );
    case "spoiler":
      return `spoiler{${tree(node.blocks)}}`;
    case "codeblock":
      return `codeblock(${node.lang ?? ""} ${JSON.stringify(node.text)})`;
    default:
      return `${node.type}[${inline(node.children)}]`;
  }
}

function subList({ start, items }: SubList): string {
  return list(start, items.map(inline));
}

function list(start: number | null, items: string[]): string {
  const shown = items.map((item) => `[${item}]`).join(" ");
  return `${start === null ? "ul" : `ol${start}`}[${shown}]`;
}

function inline(nodes: Inline[]): string {
  return nodes
    .map((node) => {
      switch (node.type) {
        case "text":
          return JSON.stringify(node.text);
        case "code":
          return `code(${JSON.stringify(node.text)})`;
        case "link":
          return `${node.suppressed ? "quietlink" : "link"}(${node.href} ${JSON.stringify(node.text)})`;
        case "mention":
          return `mention(${node.userId})`;
        case "role":
          return `role(${node.roleId})`;
        case "everyone":
        case "here":
          return node.type;
        case "channel":
          return `channel(${node.channelId})`;
        case "time":
          return `time(${node.at} ${node.style})`;
        case "emoji":
          return `emoji(${node.name} ${node.id})`;
        default:
          return `${node.type}[${inline(node.children)}]`;
      }
    })
    .join(" ");
}
