// A channel's topic (GEL-186) where its message pane shows it: the first line
// in the header, which opens the whole, and the whole in the details. It reads
// like a message, but it notifies nobody.

import { useMemo, useRef, useState } from "react";

import { useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { MessageContent } from "../messages/MessageContent.tsx";
import { topicLine } from "../servers/topic.ts";
import { useMentions } from "./mentionContext.ts";
import { useMentionRenderer } from "./mentionRenderer.tsx";
import { useServerEmoji } from "./serverEmojiContext.ts";
import { Popover } from "./ui/Popover.tsx";
import "./channelTopic.css";

export function TopicText({ topic }: { topic: string }) {
  const { roles } = useMentions();
  // Every role it names is drawn as one, though nobody was notified.
  const mention_roles = useMemo(() => roles.map((role) => role.id), [roles]);
  const renderMention = useMentionRenderer({ content: topic, mention_roles });
  return (
    <div className="lr-message-text">
      <MessageContent content={topic} renderMention={renderMention} />
    </div>
  );
}

/** In the header, after the channel's name; a phone has it in the details. */
export function ChannelTopicLine({
  topic,
  guideline = false,
}: {
  topic: string;
  /** A forum's (GEL-272). */
  guideline?: boolean;
}) {
  const t = useT(servers);
  const { members, roles, channels } = useMentions();
  const emoji = useServerEmoji();
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  return (
    <div className="channel-topic-slot">
      <button
        ref={anchor}
        type="button"
        className="channel-topic-line"
        title={t(guideline ? "channel.guidelineOpen" : "channel.topicOpen")}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((was) => !was)}
      >
        {topicLine(topic, { members, roles, channels, emoji })}
      </button>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        label={t(guideline ? "channel.guidelineLabel" : "channel.topicLabel")}
        className="channel-topic-card"
      >
        <TopicText topic={topic} />
      </Popover>
    </div>
  );
}

/** At the top of the conversation's details (GEL-148). */
export function ChannelTopicDetails({
  topic,
  guideline = false,
}: {
  topic: string;
  guideline?: boolean;
}) {
  const t = useT(servers);
  const label = t(guideline ? "channel.guidelineLabel" : "channel.topicLabel");
  return (
    <section
      className="channel-topic-details"
      aria-label={label}
      // A long one scrolls, with the arrow keys too.
      tabIndex={0}
    >
      <h2 className="ui-label">{label}</h2>
      <TopicText topic={topic} />
    </section>
  );
}
