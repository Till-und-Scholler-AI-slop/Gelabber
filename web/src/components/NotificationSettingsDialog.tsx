// Notification level and mute of a server, a category (GEL-171), a channel or
// a DM (issue #242), opened by "Mehr" in the bell's menu or a row's
// (RowMenu.tsx), which have the quick choices. A server's also has its calls
// and Live notices, ignores `@everyone` and `@here` on request and lists its
// categories and channels with a setting of their own (GEL-207). Every choice
// is saved at once.
import { Link } from "@tanstack/react-router";
import { useId, useRef, useState } from "react";

import { ApiError } from "../api/client.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { BellIcon, BellOffIcon, ChevronIcon } from "./Icons.tsx";
import { Modal } from "./Modal.tsx";
import { NotificationMenu } from "./RowMenu.tsx";
import { Button } from "./ui/Button.tsx";
import { ChoiceRow, Choices } from "./ui/ChoiceRow.tsx";
import { Select } from "./ui/Select.tsx";
import { Switch } from "./ui/Switch.tsx";
import "./notificationSettings.css";
import {
  useChangeNotificationSetting,
  useMuteClock,
  useNotificationSettings,
} from "../messages/notificationSettings.ts";
import { isMuted, type NotifyLevel } from "../messages/notifyLevel.ts";
import { useRawServer } from "../servers/queries.ts";
import { channelTag } from "../servers/overview.ts";
import { sidebarRows } from "../servers/rows.ts";
import {
  MUTES,
  levelChoices,
  levelHint,
  mutedLine,
  useNotificationActions,
  type Inherited,
} from "./notificationActions.ts";
import {
  useNotificationTarget,
  type NotificationTarget,
} from "./notificationTarget.ts";

export function NotificationSettingsHost() {
  const target = useNotificationTarget((state) => state.target);
  const close = () => useNotificationTarget.setState({ target: null });
  const t = useT(notifications);
  return (
    <Modal
      open={Boolean(target)}
      onClose={close}
      title={t("dialog.title")}
      about={target?.name}
    >
      {target ? (
        <NotificationSettingsForm
          key={`${target.scope}:${target.id}`}
          target={target}
          onDone={close}
        />
      ) : null}
    </Modal>
  );
}

/** The dialog's content; exported for its test. */
export function NotificationSettingsForm({
  target,
  onDone,
}: {
  target: NotificationTarget;
  onDone: () => void;
}) {
  const t = useT(notifications);
  const tc = useT(common);
  const muteId = useId();
  const actions = useNotificationActions(target);
  // A server of its own, not the rail's tile of all direct messages.
  const ownServer = target.scope === "server" && !target.allDms;
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const save = async (next: Promise<unknown>) => {
    setSaving(true);
    setError(null);
    try {
      await next;
    } catch (cause) {
      setError(
        cause instanceof ApiError && cause.status === 404
          ? t("dialog.gone")
          : t("dialog.notSaved"),
      );
    } finally {
      setSaving(false);
    }
  };
  const { muted, own } = actions;

  return (
    <div className="notify-settings">
      {target.dm ? null : (
        <Choices legend={t("dialog.levelLegend")}>
          {levelChoices(target, own.level, actions.inherited).map(
            ({ level, label, checked }) => (
              <ChoiceRow
                key={label}
                name={`notify-level-${target.id}`}
                checked={checked}
                disabled={saving}
                label={label}
                onChange={() => void save(actions.setLevel(level))}
              />
            ),
          )}
        </Choices>
      )}
      <div className="notify-mute">
        <label htmlFor={muteId} className="ui-label">
          {t("dialog.mute")}
        </label>
        <Select
          id={muteId}
          value={muted ? "now" : "off"}
          disabled={saving}
          onChange={(event) => {
            const picked = event.currentTarget.value;
            const length = MUTES.find(({ duration }) => duration === picked);
            if (length) void save(actions.mute(length.minutes));
            else if (picked === "off") void save(actions.unmute());
          }}
        >
          <option value="off">{t("mute.off")}</option>
          {muted ? (
            <option value="now">{mutedLine(own.muted_until)}</option>
          ) : null}
          {MUTES.filter(
            // Muted until lifted, it cannot be so again.
            ({ minutes }) => !muted || own.muted_until !== null || minutes,
          ).map(({ duration, label }) => (
            <option key={duration} value={duration}>
              {label}
            </option>
          ))}
        </Select>
        {actions.mutedAbove ? (
          <p className="ui-hint">
            {t(
              actions.mutedAbove.scope === "server"
                ? "dialog.serverMuted"
                : "dialog.categoryMuted",
            )}
          </p>
        ) : null}
      </div>
      {ownServer ? (
        <details className="ui-more">
          <summary>
            {tc("more")}
            <ChevronIcon size={16} />
          </summary>
          <Switch
            label={t("mentions.suppressEveryone")}
            checked={actions.suppressEveryone}
            disabled={saving}
            onChange={(event) =>
              void save(
                actions.setSuppressEveryone(event.currentTarget.checked),
              )
            }
          />
          <Switch
            label={t("voice.call")}
            checked={actions.voice}
            disabled={saving}
            onChange={(event) =>
              void save(actions.setVoice(event.currentTarget.checked))
            }
          />
          {/* Its own choice, whatever the level above (GEL-235). Before one
              is made it shows what the account's switch and the level make
              of it, and a click makes that the server's choice. */}
          <Switch
            id="notify-live"
            label={t("live.notices")}
            checked={actions.live}
            disabled={saving}
            onChange={(event) =>
              void save(actions.setLive(event.currentTarget.checked))
            }
          />
          <OwnSettings
            serverId={target.id}
            serverLevel={own.level ?? actions.inherited.level}
            saving={saving}
            save={save}
          />
          <Link
            to="/settings/$area"
            params={{ area: "notifications" }}
            className="settings-link"
            onClick={onDone}
          >
            {t("dialog.allSettings")}
          </Link>
        </details>
      ) : null}
      {error ? (
        <p role="alert" className="ui-field-error">
          {error}
        </p>
      ) : null}
      <MarkRead target={target} onDone={onDone} />
    </div>
  );
}

/** The server's categories (GEL-171) and channels that have a setting of
 * their own (GEL-207), in the sidebar's order, each with what it is set to
 * and a way back to what is above it. Those the member does not see are not
 * in the server's detail, and so not listed. */
function OwnSettings({
  serverId,
  serverLevel,
  saving,
  save,
}: {
  serverId: string;
  /** What a category, or a channel outside one, gets without its own. */
  serverLevel: NotifyLevel;
  saving: boolean;
  save: (next: Promise<unknown>) => Promise<void>;
}) {
  const t = useT(notifications);
  const { data: settings } = useNotificationSettings();
  const { data: server } = useRawServer(serverId);
  const change = useChangeNotificationSetting();
  const now = useMuteClock();
  if (!server) return null;
  const own = new Map(
    (settings ?? [])
      .filter((row) => row.scope !== "server")
      .map((row) => [row.id, row]),
  );
  const rows = sidebarRows(server).flatMap((row) => {
    const place =
      row.kind === "category"
        ? { id: row.category.id, name: row.category.name, category: null }
        : row.kind === "channel"
          ? {
              id: row.channel.id,
              name: channelTag(row.channel),
              category: row.channel.category_id,
            }
          : null;
    const setting = place && own.get(place.id);
    if (!setting) return [];
    const above = place.category ? own.get(place.category)?.level : null;
    const inherited: Inherited = above
      ? { level: above, from: "category" }
      : { level: serverLevel, from: "server" };
    return [{ name: place.name, setting, inherited }];
  });
  if (rows.length === 0) return null;
  return (
    <section aria-labelledby="notify-channels">
      <h3 id="notify-channels" className="ui-section">
        {t("dialog.channelsLegend")}
      </h3>
      <ul className="notify-channels">
        {rows.map(({ name, setting, inherited }) => {
          const { scope, id } = setting;
          return (
            <li key={id} className="notify-channel">
              <div className="flex min-w-0 flex-col">
                <span className="notify-channel-name">{name}</span>
                <span className="ui-hint">
                  {levelHint(
                    { scope, id, name, serverId },
                    setting.level,
                    inherited,
                  )}
                </span>
                {isMuted(setting, now) ? (
                  <span className="ui-hint inline-flex items-center gap-1">
                    <BellOffIcon size={14} />
                    {mutedLine(setting.muted_until)}
                  </span>
                ) : null}
              </div>
              <Button
                size="sm"
                disabled={saving}
                aria-label={t("channels.resetLabel", { name })}
                onClick={() =>
                  void save(change(scope, id, { level: null, muted: false }))
                }
              >
                {t("channels.reset")}
              </Button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** "Als gelesen markieren" (#245): the conversation or the whole server,
 * then the dialog closes. Like the row menu's entry, it waits for
 * something unread. */
function MarkRead({
  target,
  onDone,
}: {
  target: NotificationTarget;
  onDone: () => void;
}) {
  const t = useT(notifications);
  const { markRead, unread } = useNotificationActions(target);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  if (!unread) return null;
  return (
    <div className="flex flex-col gap-1">
      <Button
        size="sm"
        className="self-start"
        disabled={busy}
        onClick={() => {
          setBusy(true);
          setFailed(false);
          markRead()
            .then(onDone)
            .catch(() => setFailed(true))
            .finally(() => setBusy(false));
        }}
      >
        {t("dialog.markRead")}
      </Button>
      {failed ? (
        <p role="alert" className="ui-field-error">
          {t("dialog.notSaved")}
        </p>
      ) : null}
    </div>
  );
}

/** The bell in a header: shows a mute, opens its menu. */
export function NotificationBell({
  target,
  muted,
}: {
  target: NotificationTarget;
  muted: boolean;
}) {
  const t = useT(notifications);
  const bell = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        ref={bell}
        type="button"
        className="lr-header-icon notify-bell"
        aria-label={t(muted ? "bell.labelMuted" : "bell.label", {
          name: target.name,
        })}
        aria-haspopup="menu"
        aria-expanded={open}
        title={muted ? t("bell.titleMuted") : t("bell.title")}
        onClick={() => setOpen((was) => !was)}
      >
        {muted ? <BellOffIcon size={16} /> : <BellIcon size={16} />}
      </button>
      <NotificationMenu
        target={target}
        anchor={bell}
        open={open}
        onClose={() => setOpen(false)}
      />
    </>
  );
}
