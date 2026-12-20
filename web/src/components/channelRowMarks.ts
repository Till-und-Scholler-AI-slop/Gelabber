// What a channel row shows after its name (ChannelSidebar.tsx `ChannelRow`).

/** Which marks after a channel row's name show: two at most, in this
 * order (design review F25, GEL-512). The unread "@" and the Live say what
 * happens now, a draft is the user's own, the lock never changes. The
 * native app picks the same (channel_sidebar.rs `trailing_marks`). How full
 * a voice channel with a user limit is (`seats`, GEL-158) always shows and
 * takes the room of one. */
export function trailingMarks(has: {
  mention: boolean;
  live: boolean;
  seats: boolean;
  draft: boolean;
  lock: boolean;
}): { mention: boolean; live: boolean; draft: boolean; lock: boolean } {
  let room = 2;
  const take = (wanted: boolean) => {
    if (!wanted || room === 0) return false;
    room -= 1;
    return true;
  };
  const mention = take(has.mention);
  const live = take(has.live);
  take(has.seats);
  const draft = take(has.draft);
  return { mention, live, draft, lock: take(has.lock) };
}
