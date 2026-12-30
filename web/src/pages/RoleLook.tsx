// Server settings › Rollen › Aussehen: a role's name, colours (GEL-82) and
// icon, and how it shows elsewhere. Every change saves at once.

import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";

import { fieldMessage } from "../auth/rules.ts";
import { useUserId } from "../auth/scope.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { Field } from "../components/Field.tsx";
import { Modal } from "../components/Modal.tsx";
import { PaletteSwatches } from "../components/PaletteSwatches.tsx";
import { EmojiPickerLoader } from "../components/ReactionBar.tsx";
import {
  NO_SERVER_EMOJI,
  ServerEmojiContext,
} from "../components/serverEmojiContext.ts";
import { SwitchRow } from "../components/SettingsRows.tsx";
import { StyledName } from "../components/StyledName.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Strip } from "../components/ui/Strip.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { readServer, useUpdateRole } from "../servers/queries.ts";
import {
  PALETTE_COLORS,
  ROLE_COLORS,
  lookBefore,
  paletteColor,
  recolored,
  roleDescriptionEdit,
  roleRename,
  sameLook,
  secondColor,
  syncRoleName,
  type LookPatch,
  type RoleNameField,
} from "../servers/roles.ts";
import { ROLE_DESCRIPTION_MAX, ROLE_NAME_MAX } from "../servers/rules.ts";
import type { ServerDetail, ServerRole } from "../servers/types.ts";
import { savedLine, type Status } from "./roleStatus.ts";

export function RoleLook({
  server,
  role,
  status,
  locked,
  focusName,
}: {
  server: ServerDetail;
  role: ServerRole;
  status: Status;
  /** The role is above the viewer's own. */
  locked: boolean;
  /** Just made: its name is ready to change. */
  focusName: boolean;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const client = useQueryClient();
  const userId = useUserId();
  const update = useUpdateRole(server.id);
  const { errors, clearField, setFields, fromError } = useFormErrors();
  const [name, setName] = useState<RoleNameField>({
    text: role.name,
    synced: role.name,
  });
  // A rename elsewhere (or our own coming back) reaches an untouched field;
  // a refused name stays for its error.
  if (name.synced !== role.name && !errors.fields.name)
    setName(syncRoleName(name, role.name));
  const described = role.description ?? "";
  const [description, setDescription] = useState<RoleNameField>({
    text: described,
    synced: described,
  });
  if (description.synced !== described && !errors.fields.description)
    setDescription(syncRoleName(description, described));
  const nameField = useRef<HTMLInputElement>(null);
  const colorId = useId();

  useEffect(() => {
    if (!focusName) return;
    nameField.current?.focus();
    nameField.current?.select();
  }, [focusName]);

  /** The role as the cache holds it now, for clicks in quick succession. */
  const latest = () =>
    ((userId && readServer(client, userId, server.id)) || server).roles.find(
      (r) => r.id === role.id,
    ) ?? role;

  const saved = {
    onSuccess: () => status.show({ tone: "success", message: tc("saved") }),
    onError: () => status.show({ tone: "error", message: tc("notSaved") }),
  } as const;

  const rename = () => {
    const change = roleRename(server, latest(), name.text);
    if (!change) return;
    if ("code" in change) {
      setFields({ name: fieldMessage("name", change.code) });
      return;
    }
    status.clear();
    update.mutate(
      { id: role.id, patch: { name: change.name } },
      {
        onSuccess: saved.onSuccess,
        onError: (error) => {
          fromError(error);
          saved.onError();
        },
      },
    );
  };

  /** Saves a change of the role's look (GEL-82): its colours or icon. An
   * undo puts the look back as it was and offers no undo of its own. */
  const restyle = (patch: LookPatch, undo = false) => {
    const before = latest();
    if (sameLook(before, patch)) return;
    status.clear();
    update.mutate(
      { id: role.id, patch },
      {
        onSuccess: () =>
          status.show(
            savedLine(
              tc("saved"),
              undo
                ? undefined
                : {
                    label: t("roles.undo"),
                    onClick: () => restyle(lookBefore(before, patch), true),
                  },
            ),
          ),
        onError: saved.onError,
      },
    );
  };
  const [pickingIcon, setPickingIcon] = useState(false);
  const shown = paletteColor(role.color);
  const color2 = paletteColor(role.color2);

  const describe = () => {
    const edit = roleDescriptionEdit(latest(), description.text);
    if (!edit) return;
    if ("code" in edit) {
      setFields({ description: fieldMessage("description", edit.code) });
      return;
    }
    status.clear();
    update.mutate({ id: role.id, patch: edit }, saved);
  };

  /** Turns a switch of the role over: shown apart in the member list
   * (GEL-321), mentionable by anyone (GEL-107), for members to choose
   * (GEL-163). An undo offers no undo of its own. */
  const flip = (
    flag: "hoist" | "mentionable" | "self_assignable",
    value = !latest()[flag],
    undo = false,
  ) => {
    status.clear();
    update.mutate(
      { id: role.id, patch: { [flag]: value } },
      {
        onSuccess: () =>
          status.show(
            savedLine(
              tc("saved"),
              undo
                ? undefined
                : {
                    label: t("roles.undo"),
                    onClick: () => flip(flag, !value, true),
                  },
            ),
          ),
        onError: saved.onError,
      },
    );
  };

  return (
    <div className="roles-editor__look">
      <form
        className="roles-editor__name-form"
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          rename();
        }}
      >
        <Field
          ref={nameField}
          id={`role-name-${role.id}`}
          label={t("roles.nameLabel")}
          type="text"
          maxLength={ROLE_NAME_MAX}
          value={name.text}
          disabled={locked}
          onChange={(event) => {
            const text = event.target.value;
            setName((field) => ({ ...field, text }));
            clearField("name");
          }}
          onBlur={rename}
          error={errors.fields.name}
        />
      </form>
      <div className="roles-editor__group">
        <h4 id={colorId} className="roles-editor__label">
          {t("roles.colorLabel")}
        </h4>
        <p className="roles-editor__preview" aria-hidden="true">
          <StyledName
            style={{
              font: null,
              paint: shown
                ? { kind: "role", color: shown, color2 }
                : { kind: "plain" },
              icon: role.icon ? { emoji: role.icon, role: role.name } : null,
            }}
          >
            {role.name}
          </StyledName>
        </p>
        <PaletteSwatches
          name={`role-color-${role.id}`}
          labelledBy={colorId}
          colors={ROLE_COLORS}
          checked={role.color}
          label={(color) => t(`roles.colorName.${color}`)}
          disabled={locked}
          onPick={(color) => restyle(recolored(latest(), color))}
        />
        {shown ? (
          <>
            <Strip
              label={t("roles.colorMode")}
              className="roles-editor__color-mode"
              options={[
                {
                  value: "solid",
                  label: t("roles.colorMode.solid"),
                  disabled: locked,
                },
                {
                  value: "gradient",
                  label: t("roles.colorMode.gradient"),
                  disabled: locked,
                },
              ]}
              value={color2 ? "gradient" : "solid"}
              onChange={(mode) =>
                restyle({
                  color2: mode === "gradient" ? secondColor(shown) : "",
                })
              }
            />
            {color2 ? (
              <div className="roles-editor__color2">
                <h5 id={`${colorId}-2`} className="roles-editor__label">
                  {t("roles.color2Label")}
                </h5>
                <PaletteSwatches
                  name={`role-color2-${role.id}`}
                  labelledBy={`${colorId}-2`}
                  colors={PALETTE_COLORS.filter((c) => c !== shown)}
                  checked={color2}
                  label={(color) => t(`roles.colorName.${color}`)}
                  disabled={locked}
                  onPick={(color) => restyle({ color2: color })}
                />
              </div>
            ) : null}
          </>
        ) : null}
      </div>
      <div className="roles-editor__group roles-editor__icon">
        <h4 className="roles-editor__label">{t("roles.iconLabel")}</h4>
        <div className="roles-editor__icon-row">
          {role.icon ? (
            <span
              className="roles-editor__icon-shown"
              role="img"
              aria-label={role.name}
            >
              {role.icon}
            </span>
          ) : null}
          <Button
            size="sm"
            disabled={locked}
            onClick={() => setPickingIcon(true)}
          >
            {t("roles.iconPick")}
          </Button>
          {role.icon ? (
            <Button
              size="sm"
              variant="ghost"
              disabled={locked}
              onClick={() => restyle({ icon: "" })}
            >
              {t("roles.iconRemove")}
            </Button>
          ) : null}
        </div>
        {/* Standard emoji only: a role's icon shows outside its
                  server too, on desktop and in the profile card. */}
        <Modal
          open={pickingIcon}
          onClose={() => setPickingIcon(false)}
          title={t("roles.iconLabel")}
          wide
        >
          {pickingIcon ? (
            <ServerEmojiContext.Provider value={NO_SERVER_EMOJI}>
              <EmojiPickerLoader
                onSelect={(emoji) => {
                  setPickingIcon(false);
                  restyle({ icon: emoji });
                }}
              />
            </ServerEmojiContext.Provider>
          ) : null}
        </Modal>
      </div>
      <div>
        <SwitchRow
          label={t("roles.hoistLabel")}
          checked={role.hoist}
          disabled={locked}
          onChange={() => flip("hoist")}
        />
        <SwitchRow
          label={t("roles.mentionableLabel")}
          checked={role.mentionable}
          disabled={locked}
          onChange={() => flip("mentionable")}
        />
        <SwitchRow
          label={t("roles.selfAssignableLabel")}
          hint={
            role.permissions.length > 0
              ? t("roles.selfAssignableFlags")
              : undefined
          }
          checked={role.self_assignable}
          disabled={locked || role.permissions.length > 0}
          onChange={() => flip("self_assignable")}
        />
        {role.self_assignable ? (
          <form
            className="roles-editor__description"
            noValidate
            onSubmit={(event) => {
              event.preventDefault();
              describe();
            }}
          >
            <Field
              id={`role-description-${role.id}`}
              label={t("roles.descriptionLabel")}
              type="text"
              maxLength={ROLE_DESCRIPTION_MAX}
              value={description.text}
              disabled={locked}
              onChange={(event) => {
                const text = event.target.value;
                setDescription((field) => ({ ...field, text }));
                clearField("description");
              }}
              onBlur={describe}
              error={errors.fields.description}
            />
          </form>
        ) : null}
      </div>
    </div>
  );
}
