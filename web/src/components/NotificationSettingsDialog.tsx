// Notification level and mute of a server, a channel or a DM (issue #242),
// and a server's voice push and Live notices, opened by the bell in its
// header or from its row menu (RowMenu.tsx), which has the quick choices.
// A server's also ignores `@everyone` and `@here` on request and lists its
// channels with a setting of their own (GEL-207). Every choice is saved at
// once.
import { useState } from "react";

import { ApiError } from "../api/client.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { BellIcon, BellOffIcon } from "./Icons.tsx";
import { GhostButton, Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";
import { RadioCard } from "./ui/RadioCard.tsx";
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
import { channelOrder } from "../servers/rows.ts";
import {
  LEVELS,
  MUTES,
  inheritLabel,
  levelHint,
  mutedLine,
  useNotificationActions,
} from "./notificationActions.ts";
import {
  openNotificationSettings,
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
      title={
        target ? t("dialog.titleFor", { name: target.name }) : t("dialog.title")
      }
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
  const actions = useNotificationActions(target);
  const inherit = inheritLabel(target, actions.inherited);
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

  return (
    <div className="notify-settings flex flex-col gap-5">
      <section aria-labelledby="notify-mute" className="flex flex-col gap-2">
        <h3 id="notify-mute" className="text-sm font-semibold">
          {t("dialog.mute")}
        </h3>
        {actions.muted ? (
          <div className="notify-muted">
            <span className="inline-flex items-center gap-2">
              <BellOffIcon size={16} />
              {mutedLine(actions.own.muted_until)}
            </span>
            <Button
              size="sm"
              disabled={saving}
              onClick={() => void save(actions.unmute())}
            >
              {t("dialog.unmute")}
            </Button>
          </div>
        ) : (
          // One row of chips: how long, in short; named in full.
          <div
            role="group"
            aria-labelledby="notify-mute"
            className="notify-mute-row"
          >
            {MUTES.map((mute) => (
              <button
                key={mute.label}
                type="button"
                disabled={saving}
                title={mute.label}
                aria-label={mute.label}
                className="ui-chip"
                onClick={() => void save(actions.mute(mute.minutes))}
              >
                {mute.short}
              </button>
            ))}
          </div>
        )}
        <p className="ui-hint">
          {target.dm ? t("dialog.muteHint.dm") : t("dialog.muteHint.channel")}
          {actions.serverMuted ? ` ${t("dialog.serverMuted")}` : ""}
        </p>
      </section>
      {target.dm ? null : (
        <fieldset className="flex flex-col gap-2" disabled={saving}>
          <legend className="mb-1 text-sm font-semibold">
            {t("dialog.levelLegend")}
          </legend>
          {inherit ? (
            <LevelOption
              name={target.id}
              checked={actions.isLevel(null)}
              label={inherit}
              onChange={() => void save(actions.setLevel(null))}
            />
          ) : null}
          {LEVELS.map((row) => (
            <LevelOption
              key={row.level}
              name={target.id}
              checked={actions.isLevel(row.level)}
              label={row.label}
              hint={row.hint}
              onChange={() => void save(actions.setLevel(row.level))}
            />
          ))}
        </fieldset>
      )}
      {ownServer ? (
        <section
          aria-labelledby="notify-mentions"
          className="flex flex-col gap-2"
        >
          <h3 id="notify-mentions" className="text-sm font-semibold">
            {t("dialog.mentionsLegend")}
          </h3>
          <Switch
            label={t("mentions.suppressEveryone")}
            description={t("mentions.suppressEveryone.hint")}
            checked={actions.suppressEveryone}
            disabled={saving}
            onChange={(event) =>
              void save(
                actions.setSuppressEveryone(event.currentTarget.checked),
              )
            }
          />
        </section>
      ) : null}
      {ownServer ? (
        <section aria-labelledby="notify-voice" className="flex flex-col gap-2">
          <h3 id="notify-voice" className="text-sm font-semibold">
            {t("dialog.voiceLegend")}
          </h3>
          <Switch
            label={t("voice.call")}
            description={t("voice.call.hint")}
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
            description={t("live.server.hint")}
            checked={actions.live}
            disabled={saving}
            onChange={(event) =>
              void save(actions.setLive(event.currentTarget.checked))
            }
          />
        </section>
      ) : null}
      {ownServer ? (
        <OwnChannelSettings
          serverId={target.id}
          serverLevel={actions.own.level ?? actions.inherited}
          saving={saving}
          save={save}
        />
      ) : null}
      {error ? (
        <p role="alert" className="ui-field-error">
          {error}
        </p>
      ) : null}
      <div className="notify-footer">
        <MarkRead target={target} onDone={onDone} />
        <GhostButton onClick={onDone} initialFocus>
          {tc("done")}
        </GhostButton>
      </div>
    </div>
  );
}

/** The server's channels that have a setting of their own (GEL-207), in
 * the sidebar's order, each with what it is set to and a way back to the
 * server's. Channels the member does not see are not in the server's
 * detail, and so not listed. */
function OwnChannelSettings({
  serverId,
  serverLevel,
  saving,
  save,
}: {
  serverId: string;
  /** What a channel without its own level gets. */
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
      .filter((row) => row.scope === "channel")
      .map((row) => [row.id, row]),
  );
  const rows = channelOrder(server).flatMap((channel) => {
    const setting = own.get(channel.id);
    return setting ? [{ channel, setting }] : [];
  });
  return (
    <section aria-labelledby="notify-channels" className="flex flex-col gap-2">
      <h3 id="notify-channels" className="text-sm font-semibold">
        {t("dialog.channelsLegend")}
      </h3>
      {rows.length === 0 ? (
        <p className="ui-hint">{t("channels.none")}</p>
      ) : (
        <ul className="notify-channels">
          {rows.map(({ channel, setting }) => {
            const name = channelTag(channel);
            return (
              <li key={channel.id} className="notify-channel">
                <div className="flex min-w-0 flex-col">
                  <span className="notify-channel-name">{name}</span>
                  <span className="ui-hint">
                    {levelHint(
                      { scope: "channel", id: channel.id, name, serverId },
                      setting.level,
                      serverLevel,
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
                    void save(
                      change("channel", channel.id, {
                        level: null,
                        muted: false,
                      }),
                    )
                  }
                >
                  {t("channels.reset")}
                </Button>
              </li>
            );
          })}
        </ul>
      )}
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
  return (
    <div className="flex flex-col gap-1">
      <Button
        size="sm"
        className="self-start"
        disabled={busy || !unread}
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

function LevelOption({
  name,
  checked,
  label,
  hint,
  onChange,
}: {
  name: string;
  checked: boolean;
  label: string;
  hint?: string;
  onChange: () => void;
}) {
  return (
    <RadioCard
      name={`notify-level-${name}`}
      checked={checked}
      onChange={onChange}
      label={label}
      description={hint}
    />
  );
}

/** The bell in a header: shows a mute, opens the dialog. */
export function NotificationBell({
  target,
  muted,
}: {
  target: NotificationTarget;
  muted: boolean;
}) {
  const t = useT(notifications);
  return (
    <button
      type="button"
      className="lr-header-icon notify-bell"
      aria-label={t(muted ? "bell.labelMuted" : "bell.label", {
        name: target.name,
      })}
      title={muted ? t("bell.titleMuted") : t("bell.title")}
      onClick={() => openNotificationSettings(target)}
    >
      {muted ? <BellOffIcon size={16} /> : <BellIcon size={16} />}
    </button>
  );
}
