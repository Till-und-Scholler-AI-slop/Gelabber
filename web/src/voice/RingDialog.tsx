// "Leute holen" (GEL-202): whoever may still join the call, to ring them
// into it.

import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useState } from "react";

import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { Avatar } from "../components/Avatar.tsx";
import { LinkIcon } from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { Modal } from "../components/Modal.tsx";
import { Picker, type PickerOption } from "../components/Picker.tsx";
import { notifyError } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { ringCandidates, ringMember } from "../servers/api.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import { EMPTY_OCCUPANCY, useVoiceRoster } from "./roster.ts";
import { memberPicture } from "../people/displayName.ts";

type RingDialogProps = {
  server: ServerDetail;
  channelId: string;
  onClose: () => void;
  /** Opens the invite link's dialog instead; absent for those who may not
   * invite. */
  onInvite?: () => void;
};

export function RingDialog({
  open,
  ...props
}: RingDialogProps & { open: boolean }) {
  const t = useT(voice);
  return (
    <Modal
      open={open}
      onClose={props.onClose}
      title={t("ring.open")}
      footer={
        props.onInvite ? (
          <Button
            variant="ghost"
            icon={<LinkIcon size={16} />}
            onClick={props.onInvite}
          >
            {t("ring.invite")}
          </Button>
        ) : undefined
      }
    >
      {open ? <RingPicker {...props} /> : null}
    </Modal>
  );
}

function RingPicker({ server, channelId }: RingDialogProps) {
  const t = useT(voice);
  const tc = useT(common);
  const client = useQueryClient();
  const me = useUserId();
  const [query, setQuery] = useState("");
  // Whoever comes or goes changes the list; as one string, so that no other
  // news of the roster does.
  const inside = useVoiceRoster((state) =>
    Object.entries(state.byServer[server.id] ?? EMPTY_OCCUPANCY)
      .filter(([, seat]) => seat.channelId === channelId)
      .map(([userId]) => userId)
      .sort()
      .join(" "),
  );
  const key = ["user", me, scopeGeneration(), "ring", channelId];
  const candidates = useQuery({
    queryKey: [...key, inside],
    queryFn: ({ signal }) => ringCandidates(channelId, signal),
    staleTime: 0,
    placeholderData: keepPreviousData,
    // Again once the first "Angefragt" is over.
    refetchInterval: ({ state }) => {
      const waits = (state.data?.members ?? []).flatMap(
        (row) => row.retry_after ?? [],
      );
      return waits.length > 0 ? Math.min(...waits) * 1000 : false;
    },
  });
  const ring = useMutation({
    mutationFn: (userId: string) => ringMember(channelId, userId),
    onError: (error) => notifyError(error),
    // Who was rung, and who turned out not to be there any more.
    onSettled: () => client.invalidateQueries({ queryKey: key }),
  });

  if (candidates.error && !candidates.data)
    return (
      <LoadError
        message={t("ring.failed")}
        pending={candidates.isFetching}
        onRetry={() => void candidates.refetch()}
      />
    );

  const seated = new Set(inside.split(" "));
  const members = new Map(server.members.map((row) => [row.user_id, row]));
  const wanted = query.trim().toLocaleLowerCase();
  const options = (candidates.data?.members ?? [])
    .flatMap((row): PickerOption<Member>[] => {
      const member = members.get(row.user_id);
      if (!member || seated.has(row.user_id)) return [];
      if (
        ![member.name, member.username].some((name) =>
          name?.toLocaleLowerCase().includes(wanted),
        )
      )
        return [];
      const asked = row.retry_after !== undefined;
      return [
        {
          id: member.user_id,
          value: member,
          label: member.name,
          icon: (
            <Avatar
              id={member.user_id}
              name={member.name}
              url={memberPicture(member)}
              decorative
            />
          ),
          trailing: asked ? (
            <span className="shell-picker-badge">{t("ring.asked")}</span>
          ) : null,
          disabled: asked,
        },
      ];
    })
    .sort((a, b) => a.label.localeCompare(b.label));

  return (
    <Picker
      label={t("ring.search")}
      placeholder={t("ring.searchPlaceholder")}
      query={query}
      onQuery={setQuery}
      options={options}
      onPick={(option) => ring.mutate(option.id)}
      busy={ring.isPending}
      empty={
        candidates.isPending
          ? tc("loading")
          : wanted
            ? t("ring.empty", { query: query.trim() })
            : t("ring.none")
      }
    />
  );
}
