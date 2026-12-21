// "Neue Nachricht": friends, people already written to, and everyone from
// the servers you share, whose conversation starts as a message request
// (#563). One person picked opens the conversation, new or existing; two
// to nine friends make a group (GEL-311).

import { useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import {
  useEffect,
  useEffectEvent,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";

import { stampHolds, takeStamp, useUserId } from "../auth/scope.ts";
import {
  dmCandidates,
  filterCandidates,
  peopleNamed,
  type DmCandidate,
} from "../dms/people.ts";
import { useDirectoryStatus } from "../discover/queries.ts";
import { findCachedDm, useDms, useOpenDm } from "../dms/queries.ts";
import { groupErrorText } from "../dms/groupErrors.ts";
import { useCreateGroup } from "../dms/groupQueries.ts";
import { GROUP_PICK_MAX, pickable, togglePick } from "../dms/pick.ts";
import { GROUP_NAME_MAX, REQUEST_MESSAGE_LIMIT } from "../dms/types.ts";
import { useFriends } from "../friends/queries.ts";
import { useNicknames } from "../people/nicknames.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { useServerDetails, useServers } from "../servers/queries.ts";
import { Avatar } from "./Avatar.tsx";
import { Modal } from "./Modal.tsx";
import { Picker } from "./Picker.tsx";
import { Button } from "./ui/Button.tsx";
import { buttonClass } from "./ui/buttonClass.ts";
import { fieldDescription } from "./ui/fieldDescription.ts";
import { FormField } from "./ui/FormField.tsx";
import { Input } from "./ui/Input.tsx";
import "../dms/groups.css";
import { useT } from "../i18n/catalog.ts";
import { dms as dmsCatalog } from "../i18n/catalogs/dms.ts";
import { common } from "../i18n/catalogs/common.ts";

export function NewMessageDialog({
  open,
  name = "",
  onClose,
}: {
  open: boolean;
  /** Who to write to (GEL-85): opens the conversation when exactly one
   *  person has that name, and else searches for it. */
  name?: string;
  onClose: () => void;
}) {
  const t = useT(dmsCatalog);
  return (
    <Modal open={open} onClose={onClose} title={t("newMessage")}>
      {open ? <NewMessageBody name={name} onClose={onClose} /> : null}
    </Modal>
  );
}

function NewMessageBody({
  name,
  onClose,
}: {
  name: string;
  onClose: () => void;
}) {
  const t = useT(dmsCatalog);
  const tf = useT(friendsCatalog);
  const tc = useT(common);
  const client = useQueryClient();
  const { data: friendList, isPending: friendsPending } = useFriends();
  const navigate = useNavigate();
  const me = useUserId();
  const [query, setQuery] = useState(name);
  const { data: servers, isPending } = useServers();
  const details = useServerDetails((servers ?? []).map((server) => server.id));
  const { data: dms, isPending: dmsPending } = useDms();
  const openDm = useOpenDm();
  const createGroup = useCreateGroup();
  const { data: directory } = useDirectoryStatus();
  const [picked, setPicked] = useState<readonly DmCandidate[]>([]);
  const [groupName, setGroupName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const nameId = useId();
  // A pick still on its way when the dialog closed must not navigate.
  const request = useRef(0);
  useEffect(
    () => () => {
      request.current += 1;
    },
    [],
  );
  const people = useMemo(
    () =>
      dmCandidates(
        details,
        dms ?? [],
        me,
        friendList?.friends.map((f) => f.user) ?? [],
      ),
    [details, dms, me, friendList],
  );
  const loading = isPending || details.length < (servers?.length ?? 0);

  const write = (person: DmCandidate) => {
    const stamp = takeStamp();
    const current = ++request.current;
    const go = (id: string) => {
      if (!stampHolds(stamp) || current !== request.current) return;
      onClose();
      void navigate({ to: "/d/$channelId", params: { channelId: id } });
    };
    const cached = person.dmId ?? findCachedDm(client, me, person.id)?.id;
    if (cached) go(cached);
    else openDm.mutate(person.id, { onSuccess: (dm) => go(dm.id) });
  };

  // Two or more friends: a group of them and the viewer, named or not.
  const group = picked.length >= 2;
  const nameTooLong = [...groupName.trim()].length > GROUP_NAME_MAX;
  const start = () => {
    const [first] = picked;
    if (!first) return;
    if (!group) {
      write(first);
      return;
    }
    if (nameTooLong) return;
    const stamp = takeStamp();
    const current = ++request.current;
    setError(null);
    createGroup.mutate(
      {
        userIds: picked.map((person) => person.id),
        name: groupName.trim() || null,
      },
      {
        onSuccess: (created) => {
          if (!stampHolds(stamp) || current !== request.current) return;
          onClose();
          void navigate({
            to: "/d/$channelId",
            params: { channelId: created.id },
          });
        },
        onError: (failure) => {
          if (current !== request.current) return;
          setError(`${t("newMessage.groupFailed")} ${groupErrorText(failure)}`);
        },
      },
    );
  };
  const nameError = nameTooLong
    ? t("group.nameTooLong", { max: GROUP_NAME_MAX })
    : null;

  const nicknames = useNicknames();
  // Not before everyone is known: a second person may have the name.
  const known = !loading && !friendsPending && !dmsPending;
  const writeToNamed = useEffectEvent(() => {
    if (!name || query !== name) return;
    const named = peopleNamed(people, name);
    if (named.length === 1) write(named[0]);
  });
  useEffect(() => {
    if (known) writeToNamed();
  }, [known]);

  return (
    <>
      <p className="group-dialog__note">{t("newMessage.hint")}</p>
      <Picker
        label={t("newMessage.people")}
        placeholder={t("newMessage.placeholder")}
        query={query}
        onQuery={setQuery}
        busy={openDm.isPending || createGroup.isPending}
        options={filterCandidates(people, query, nicknames).map((person) => ({
          id: person.id,
          value: person,
          checked: picked.some((one) => one.id === person.id),
          disabled:
            !picked.some((one) => one.id === person.id) &&
            !pickable(picked, person),
          label: nicknames.get(person.id) ?? person.name,
          detail: person.dmId
            ? t("newMessage.continue")
            : person.friend
              ? tf("newMessage.friend")
              : tf("newMessage.request", {
                  servers: person.servers.join(", "),
                }),
          // On a line of its own: with the servers it would not fit.
          note:
            person.dmId || person.friend
              ? null
              : tf("newMessage.requestRule", { count: REQUEST_MESSAGE_LIMIT }),
          icon: (
            <Avatar
              id={person.id}
              name={person.name}
              url={person.avatar_url}
              decorative
            />
          ),
        }))}
        onPick={(option) => {
          setError(null);
          setPicked((current) => togglePick(current, option.value));
          setQuery("");
        }}
        empty={
          loading
            ? tc("loading")
            : people.length === 0
              ? t("newMessage.nobody")
              : t("newMessage.notFound", { query: query.trim() })
        }
      />
      {picked.length > 0 ? (
        <div className="new-message-group">
          {group ? (
            <FormField
              id={nameId}
              label={t("newMessage.groupName")}
              error={nameError}
            >
              <Input
                id={nameId}
                autoComplete="off"
                value={groupName}
                invalid={nameTooLong}
                aria-describedby={fieldDescription(nameId, {
                  error: nameError,
                })}
                onChange={(event) => setGroupName(event.target.value)}
              />
            </FormField>
          ) : null}
          <p className="group-dialog__note" role="status">
            {picked.length >= GROUP_PICK_MAX
              ? t("newMessage.limit", { max: GROUP_PICK_MAX })
              : t("newMessage.picked", { count: picked.length })}
          </p>
          {error ? (
            <p className="group-dialog__error" role="alert">
              {error}
            </p>
          ) : null}
          <div className="shell-picker-actions">
            <Button
              variant="primary"
              disabled={nameTooLong}
              pending={openDm.isPending || createGroup.isPending}
              pendingLabel={t(
                group ? "newMessage.createGroup" : "newMessage.write",
              )}
              onClick={start}
            >
              {t(group ? "newMessage.createGroup" : "newMessage.write")}
            </Button>
          </div>
        </div>
      ) : null}
      {/* Outside the picker's live region: read out is only the text. */}
      {!loading && people.length === 0 ? (
        <div className="shell-picker-actions">
          <Link
            to="/d/friends"
            search={{ tab: "add" }}
            onClick={onClose}
            className={buttonClass()}
          >
            {t("newMessage.friendCode")}
          </Link>
          {directory?.enabled ? (
            <Link to="/discover" onClick={onClose} className={buttonClass()}>
              {t("newMessage.discover")}
            </Link>
          ) : null}
        </div>
      ) : null}
    </>
  );
}
