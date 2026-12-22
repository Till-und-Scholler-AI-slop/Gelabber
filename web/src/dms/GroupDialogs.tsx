// A group conversation's own dialogs (GEL-311): its name and members, with
// the way to add friends and to leave, and the friends to add.

import { useId, useMemo, useState, type FormEvent } from "react";

import { useUserId } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { Avatar } from "../components/Avatar.tsx";
import { Modal } from "../components/Modal.tsx";
import { Picker } from "../components/Picker.tsx";
import { personName } from "../components/personName.ts";
import { Button } from "../components/ui/Button.tsx";
import { fieldDescription } from "../components/ui/fieldDescription.ts";
import { FormField } from "../components/ui/FormField.tsx";
import { Input } from "../components/ui/Input.tsx";
import { useFriends } from "../friends/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { dms } from "../i18n/catalogs/dms.ts";
import { useNicknames } from "../people/nicknames.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import { filterCandidates, type DmCandidate } from "./people.ts";
import { groupErrorText } from "./groupErrors.ts";
import {
  useAddGroupMembers,
  useLeaveGroup,
  useRenameGroup,
} from "./groupQueries.ts";
import { pickable, togglePick } from "./pick.ts";
import { GROUP_MEMBER_LIMIT, GROUP_NAME_MAX, type Group } from "./types.ts";
import "./groups.css";

/** The group's name, its members, and the ways to add friends and leave. */
export function GroupDialog({
  group,
  open,
  onClose,
  onAdd,
  onProfile,
}: {
  group: Group;
  open: boolean;
  onClose: () => void;
  onAdd: () => void;
  onProfile: (userId: string) => void;
}) {
  const t = useT(dms);
  const tc = useT(common);
  const leave = useLeaveGroup();
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("group.membersTitle")}
      footer={
        <>
          <Button
            variant="danger-outline"
            onClick={() => {
              onClose();
              void leave(group, true);
            }}
          >
            {t("group.leave")}
          </Button>
          <Button variant="ghost" onClick={onClose}>
            {tc("close")}
          </Button>
        </>
      }
    >
      {open ? (
        <div className="group-dialog">
          <RenameForm key={group.id} group={group} />
          <MemberList group={group} onProfile={onProfile} />
          <Button
            onClick={onAdd}
            disabled={group.members.length >= GROUP_MEMBER_LIMIT}
          >
            {t("group.add")}
          </Button>
          <p className="group-dialog__note">
            {group.members.length >= GROUP_MEMBER_LIMIT
              ? t("group.full", { max: GROUP_MEMBER_LIMIT })
              : t("group.room", {
                  count: GROUP_MEMBER_LIMIT - group.members.length,
                })}
          </p>
        </div>
      ) : null}
    </Modal>
  );
}

function RenameForm({ group }: { group: Group }) {
  const t = useT(dms);
  const fieldId = useId();
  const rename = useRenameGroup();
  const [value, setValue] = useState(group.name ?? "");
  const [error, setError] = useState<string | null>(null);
  const hint = t("group.nameHint");
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const name = value.trim();
    if ([...name].length > GROUP_NAME_MAX) {
      setError(t("group.nameTooLong", { max: GROUP_NAME_MAX }));
      return;
    }
    rename.mutate(
      { id: group.id, name: name || null },
      {
        onSuccess: () => setValue(name),
        onError: (failure) =>
          setError(`${t("group.notRenamed")} ${groupErrorText(failure)}`),
      },
    );
  };
  const unchanged = value.trim() === (group.name ?? "");
  return (
    <form className="group-dialog__rename" onSubmit={onSubmit} noValidate>
      <FormField id={fieldId} label={t("group.name")} hint={hint} error={error}>
        <Input
          id={fieldId}
          autoComplete="off"
          value={value}
          maxLength={GROUP_NAME_MAX * 2}
          invalid={Boolean(error)}
          aria-describedby={fieldDescription(fieldId, { error, hint })}
          onChange={(event) => {
            setValue(event.target.value);
            setError(null);
          }}
        />
      </FormField>
      <Button
        type="submit"
        disabled={unchanged}
        pending={rename.isPending}
        pendingLabel={t("group.save")}
      >
        {t("group.save")}
      </Button>
    </form>
  );
}

function MemberList({
  group,
  onProfile,
}: {
  group: Group;
  onProfile: (userId: string) => void;
}) {
  const t = useT(dms);
  const viewer = useUserId();
  const shown = useShownPerson();
  return (
    <section aria-label={t("group.membersTitle")}>
      <h3 className="group-dialog__heading">
        {t("group.members", { count: group.members.length })}
      </h3>
      <ul className="group-dialog__members">
        {group.members.map((member) => {
          const name =
            member.id === viewer
              ? t("group.you", { name: personName(member) })
              : shown(member).name;
          const face = (
            <>
              <Avatar
                id={member.id}
                name={member.name}
                url={member.avatar_url}
                decorative
              />
              <span>{name}</span>
            </>
          );
          return (
            <li key={member.id}>
              {member.deleted || member.id === viewer ? (
                <span className="group-dialog__member">{face}</span>
              ) : (
                <button
                  type="button"
                  className="group-dialog__member"
                  aria-haspopup="dialog"
                  onClick={() => onProfile(member.id)}
                >
                  {face}
                </button>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** Friends not in the group yet, as many as it has room for. */
export function AddFriendsDialog({
  group,
  open,
  onClose,
}: {
  group: Group;
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(dms);
  return (
    <Modal open={open} onClose={onClose} title={t("group.add")}>
      {open ? <AddFriendsBody group={group} onClose={onClose} /> : null}
    </Modal>
  );
}

function AddFriendsBody({
  group,
  onClose,
}: {
  group: Group;
  onClose: () => void;
}) {
  const t = useT(dms);
  const tc = useT(common);
  const { data: friendList, isPending } = useFriends();
  const nicknames = useNicknames();
  const me = useSession((s) => s.user?.id);
  const add = useAddGroupMembers();
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<readonly DmCandidate[]>([]);
  const [error, setError] = useState<string | null>(null);
  const room = Math.max(0, GROUP_MEMBER_LIMIT - group.members.length);
  const candidates = useMemo(() => {
    const members = new Set(group.members.map((member) => member.id));
    return (friendList?.friends ?? []).flatMap(({ user }) =>
      members.has(user.id) || user.id === me
        ? []
        : [
            {
              id: user.id,
              name: user.name,
              otherNames: [user.username],
              avatar_url: user.avatar_url,
              servers: [],
              dmId: null,
              friend: true,
            } satisfies DmCandidate,
          ],
    );
  }, [friendList, group.members, me]);
  const submit = () => {
    if (picked.length === 0) return;
    setError(null);
    add.mutate(
      { id: group.id, userIds: picked.map((person) => person.id) },
      {
        onSuccess: onClose,
        onError: (failure) => setError(groupErrorText(failure)),
      },
    );
  };
  return (
    <>
      <Picker
        label={t("group.add")}
        placeholder={t("newMessage.placeholder")}
        query={query}
        onQuery={setQuery}
        busy={add.isPending}
        options={filterCandidates(candidates, query, nicknames).map(
          (person) => {
            const checked = picked.some((one) => one.id === person.id);
            return {
              id: person.id,
              value: person,
              label: nicknames.get(person.id) ?? person.name,
              icon: (
                <Avatar
                  id={person.id}
                  name={person.name}
                  url={person.avatar_url}
                  decorative
                />
              ),
              checked,
              disabled: !checked && !pickable(picked, person, room),
            };
          },
        )}
        onPick={(option) => {
          setError(null);
          setPicked((current) => togglePick(current, option.value, room));
        }}
        empty={
          isPending
            ? tc("loading")
            : room === 0
              ? t("group.full", { max: GROUP_MEMBER_LIMIT })
              : candidates.length === 0
                ? t("group.addNobody")
                : t("newMessage.notFound", { query: query.trim() })
        }
      />
      <p className="group-dialog__note">
        {picked.length >= room
          ? t("group.full", { max: GROUP_MEMBER_LIMIT })
          : t("group.room", { count: room - picked.length })}
      </p>
      {error ? (
        <p className="group-dialog__error" role="alert">
          {error}
        </p>
      ) : null}
      <div className="shell-picker-actions">
        <Button variant="ghost" onClick={onClose}>
          {tc("cancel")}
        </Button>
        <Button
          variant="primary"
          disabled={picked.length === 0}
          pending={add.isPending}
          pendingLabel={t("group.addPicked", { count: picked.length })}
          onClick={submit}
        >
          {t("group.addPicked", { count: Math.max(1, picked.length) })}
        </Button>
      </div>
    </>
  );
}
