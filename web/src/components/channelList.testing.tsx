import type { ComponentProps } from "react";

import type { ChannelList } from "./ChannelSidebar.tsx";

const noop = () => {};

/** For tests: a channel list where nobody is live and nothing answers; a test
 * names the handler it watches after it. */
export const quietList = {
  liveChannels: {},
  manageChannels: false,
  onEditChannel: noop,
  onDuplicateChannel: noop,
  onCreateChannel: noop,
  onEditCategory: noop,
  onOpenProfile: noop,
  onSetStatus: noop,
  onChannelNotifications: noop,
  onCategoryNotifications: noop,
} satisfies Partial<ComponentProps<typeof ChannelList>>;
