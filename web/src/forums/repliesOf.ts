import { REPLY_COUNT_CAP, type PostCard } from "./types.ts";

/** How many replies a post has, as its card says it: "999+" from the cap on. */
export const repliesOf = ({ reply_count }: Pick<PostCard, "reply_count">) =>
  reply_count >= REPLY_COUNT_CAP
    ? `${REPLY_COUNT_CAP - 1}+`
    : String(reply_count);
