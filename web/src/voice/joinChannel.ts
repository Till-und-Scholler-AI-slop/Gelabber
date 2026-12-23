// Joining a voice channel from wherever it is offered: "Beitreten" and the
// free seats on its page, its row in the channel list (double click, the
// row's button, its menu), the call bar, the community overview and
// "Zuschauen"; and the call of a conversation (GEL-322): "Anrufen",
// "Beitreten" and "Annehmen". Each of them goes through `joinCall`.
import { scopeGeneration, stampHolds } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { blocksAuthor } from "../blocks/queries.ts";
import { chooseAction, confirmAction } from "../components/confirm.ts";
import { notify, notifyError } from "../components/toasts.ts";
import { answerCall } from "../dms/api.ts";
import { conversationName } from "../dms/group.ts";
import { dmKeys } from "../dms/queries.ts";
import type { Conversation } from "../dms/types.ts";
import { translate } from "../i18n/catalog.ts";
import { auth as authTexts } from "../i18n/catalogs/auth.ts";
import { servers as serverTexts } from "../i18n/catalogs/servers.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { isDmTopic } from "../messages/notify.ts";
import { nicknamesOf } from "../people/nicknames.ts";
import { queryClient } from "../queryClient.ts";
import { contentNotice } from "../servers/contentWarning.ts";
import { can } from "../servers/permissions.ts";
import { previewing } from "../servers/preview.ts";
import {
  acknowledgeContent,
  ensureServer,
  readServer,
} from "../servers/queries.ts";
import { activeHold, holdSentence } from "../servers/timeout.ts";
import type { Server } from "../servers/types.ts";
import { useVoiceRoster } from "./roster.ts";
import { seatElsewhere, type Seat } from "./seatElsewhere.ts";
import { joinVoice } from "./session.ts";
import { keptOut } from "./userLimit.ts";
import { useVoice } from "./voiceStore.ts";

type Membership = Pick<Server, "id" | "role" | "permissions">;

type CallInput = Omit<Parameters<typeof joinVoice>[0], "takeOver">;

/** Whether the signed-in user may join `server`'s voice channels: never
 * while it is previewed as a role (GEL-110). */
export function canJoinVoice(server: Membership | undefined): boolean {
  return can(server, "join_voice") && !previewing(server?.id);
}

/**
 * Joins `channel`, or moves the running call there. Without the permission
 * it does nothing and returns `false`.
 */
export function joinChannel(
  server: Membership,
  channel: { id: string; name: string },
): boolean {
  if (!canJoinVoice(server)) return false;
  joinCall({
    serverId: server.id,
    channelId: channel.id,
    channelName: channel.name,
  });
  return true;
}

/**
 * A join the user asked for. A full channel (GEL-158) only says so, and a
 * running call stays where it is. Otherwise it asks first for a content
 * notice not confirmed yet (GEL-264), then when someone the user blocks is
 * in the channel (GEL-155), then when it leaves the running call for a
 * conversation's or a conversation's for another (GEL-322), then when the
 * account sits in a voice channel on another device (GEL-304): move the call
 * here, join as well, or not at all. `joined` runs once it joined. A rejoin
 * nobody asked for (after a reload, a lost connection) calls `joinVoice` and
 * never asks.
 */
export function joinCall(input: CallInput, joined?: () => void): void {
  // A role preview sends nothing, a call included (GEL-110).
  if (previewing(input.serverId)) return;
  offerJoin(input, { join: joinNow(joined) });
}

/**
 * "Annehmen" (GEL-322): the same questions, then the server hears it, and
 * the call is joined if it still rang. `taken` runs once the questions are
 * answered.
 */
export function acceptCall(input: CallInput, taken: () => void): void {
  offerJoin(input, {
    join: (last) => {
      taken();
      void answerCall(input.channelId, true).then((open) => {
        if (open) joinVoice(last);
      }, notifyError);
    },
  });
}

type JoinInput = Parameters<typeof joinVoice>[0];

type Offer = {
  /** After every question was answered with yes. */
  join: (input: JoinInput) => void;
  /** The user leaves the running call for this one. */
  switches?: boolean;
};

const joinNow = (joined?: () => void) => (input: JoinInput) => {
  joinVoice(input);
  joined?.();
};

/**
 * "Erneut versuchen" for the user's own failed or lost call: it joins
 * again as the user, so a role preview of its server holds it back no
 * more than it holds back the running call (GEL-110).
 */
export function retryCall(input: CallInput): void {
  offerJoin(input, { join: joinNow() });
}

/** The channels, each as `account/channel`, this page joined in spite of
 * someone blocked: it asks once for each. */
const joinedAnyway = new Set<string>();

/** Whether someone `self` blocks is in the channel; no while the block
 * list loads. */
function blockedInside(self: string, { serverId, channelId }: Seat): boolean {
  const seats = useVoiceRoster.getState().byServer[serverId] ?? {};
  return Object.entries(seats).some(
    ([userId, seat]) =>
      seat.channelId === channelId &&
      blocksAuthor(queryClient, self, scopeGeneration(), userId),
  );
}

function offerJoin(input: CallInput, offer: Offer): void {
  const self = useSession.getState().user?.id;
  const server = self
    ? readServer(queryClient, self, input.serverId)
    : undefined;
  const conversation = isDmTopic(input.serverId, input.channelId);
  // A ring can come from a server not opened yet: what may stand before the
  // call is read first.
  if (self && !server && !conversation) {
    const stamp = { userId: self, generation: scopeGeneration() };
    void ensureServer(queryClient, stamp, input.serverId).then(
      () => {
        if (stampHolds(stamp)) offerJoin(input, offer);
      },
      (error: unknown) => {
        if (stampHolds(stamp))
          notifyError(error, translate(serverTexts, "load.server"));
      },
    );
    return;
  }
  // A timeout (GEL-113), rules not accepted yet (GEL-160) or a waiting
  // period (GEL-157) in the server keeps the user out of its calls: it says
  // so instead of joining.
  const hold = server ? activeHold(server) : null;
  if (hold) {
    notify(holdSentence(hold));
    return;
  }
  // The notice on the page of a marked channel or an 18+ server (GEL-264)
  // comes before the call too, wherever it is joined from.
  const notice = server ? contentNotice(server, input.channelId) : null;
  if (notice) {
    void confirmAction({
      title: translate(serverTexts, `contentNotice.${notice.warning}`),
      confirmLabel: translate(
        serverTexts,
        `contentNotice.${notice.warning}Confirm`,
      ),
      tone: "neutral",
    }).then(async (confirmed) => {
      if (
        confirmed &&
        (await acknowledgeContent(queryClient, input.serverId, notice))
      )
        offerJoin(input, offer);
    });
    return;
  }
  const channel = server?.channels.find((c) => c.id === input.channelId);
  if (
    self &&
    server &&
    channel &&
    keptOut(
      server,
      channel,
      useVoiceRoster.getState().byServer[input.serverId] ?? {},
      self,
    )
  ) {
    notify(translate(authTexts, "error.channelFull"));
    return;
  }
  const asked = `${self}/${input.channelId}`;
  if (self && !joinedAnyway.has(asked) && blockedInside(self, input)) {
    void confirmAction({
      title: translate(
        texts,
        conversation ? "call.blockedInsideCall" : "call.blockedInside",
      ),
      message: translate(texts, "call.blockedInsideHint"),
      confirmLabel: translate(texts, "call.joinAnyway"),
      tone: "neutral",
    }).then((confirmed) => {
      if (!confirmed) return;
      joinedAnyway.add(asked);
      offerJoin(input, offer);
    });
    return;
  }
  const state = useVoice.getState();
  const here =
    state.status === "joined" && state.serverId && state.channelId
      ? { serverId: state.serverId, channelId: state.channelId }
      : null;
  if (
    here &&
    here.channelId !== input.channelId &&
    (conversation || isDmTopic(here.serverId, here.channelId)) &&
    !offer.switches
  ) {
    void confirmAction({
      title: translate(texts, "call.switch"),
      message: translate(texts, "call.switchHint", {
        name: state.channelName || translate(texts, "call.voiceChannel"),
      }),
      confirmLabel: translate(texts, "call.switchConfirm"),
      tone: "neutral",
    }).then((confirmed) => {
      if (confirmed) offerJoin(input, { ...offer, switches: true });
    });
    return;
  }
  const elsewhere = self
    ? seatElsewhere(useVoiceRoster.getState().byServer, self, here)
    : null;
  if (!self || !elsewhere) {
    offer.join(input);
    return;
  }
  void chooseAction({
    title: isDmTopic(elsewhere.serverId, elsewhere.channelId)
      ? translate(texts, "call.elsewhereCall", {
          name: channelName(self, elsewhere),
        })
      : translate(texts, "call.elsewhere", {
          channel: channelName(self, elsewhere),
        }),
    confirmLabel: translate(texts, "call.moveHere"),
    alternateLabel: translate(texts, "call.joinAsWell"),
    tone: "neutral",
  }).then((answer) => {
    if (answer === false) return;
    offer.join({ ...input, takeOver: answer === true });
  });
}

function channelName(self: string, seat: Seat): string {
  if (isDmTopic(seat.serverId, seat.channelId)) {
    const conversation = queryClient
      .getQueryData<Conversation[]>(dmKeys.list(self, scopeGeneration()))
      ?.find((row) => row.id === seat.channelId);
    return conversation
      ? conversationName(conversation, self, nicknamesOf(self))
      : translate(texts, "call.conversation");
  }
  return (
    readServer(queryClient, self, seat.serverId)?.channels.find(
      (channel) => channel.id === seat.channelId,
    )?.name ?? translate(texts, "call.voiceChannel")
  );
}
