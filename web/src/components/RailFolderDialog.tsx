// The dialogs of the rail's folders (GEL-192): what a new one holds and is
// called, and another name for one.

import { useId, useState, type FormEvent } from "react";

import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { FOLDER_NAME_MAX } from "../servers/railLayout.ts";
import type { RailFolder, Server } from "../servers/types.ts";
import { Field } from "./Field.tsx";
import { GhostButton, Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";
import { Checkbox } from "./ui/Checkbox.tsx";

export type RailFolderAsk =
  /** A folder with this server and others. */
  { create: Server } | { rename: RailFolder };

export function RailFolderDialog({
  ask,
  servers,
  onClose,
  onCreate,
  onRename,
}: {
  ask: RailFolderAsk | null;
  servers: readonly Server[];
  onClose: () => void;
  /** `ids` are the folder's servers, the one it is made from first. */
  onCreate: (name: string | null, ids: string[]) => void;
  onRename: (folder: string, name: string | null) => void;
}) {
  const t = useT(shell);
  return (
    <Modal
      open={ask !== null}
      onClose={onClose}
      title={t(
        ask && "rename" in ask ? "railFolder.renameTitle" : "railFolder.new",
      )}
    >
      {ask ? (
        <FolderForm
          server={"create" in ask ? ask.create : null}
          others={
            "create" in ask
              ? servers.filter((server) => server.id !== ask.create.id)
              : []
          }
          initialName={"rename" in ask ? (ask.rename.name ?? "") : ""}
          onClose={onClose}
          onSubmit={(name, chosen) => {
            onClose();
            if ("rename" in ask) onRename(ask.rename.id, name);
            else onCreate(name, [ask.create.id, ...chosen]);
          }}
        />
      ) : null}
    </Modal>
  );
}

function FolderForm({
  server,
  others,
  initialName,
  onClose,
  onSubmit,
}: {
  /** The one a new folder is made from. */
  server: Server | null;
  others: readonly Server[];
  initialName: string;
  onClose: () => void;
  onSubmit: (name: string | null, chosen: string[]) => void;
}) {
  const t = useT(shell);
  const tc = useT(common);
  const id = useId();
  const [name, setName] = useState(initialName);
  const [chosen, setChosen] = useState<readonly string[]>([]);
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    onSubmit(
      name.trim() || null,
      others.map((other) => other.id).filter((other) => chosen.includes(other)),
    );
  };
  return (
    <form onSubmit={submit} noValidate className="flex flex-col gap-5">
      <Field
        id={`${id}-name`}
        label={t("railFolder.name")}
        hint={t("railFolder.nameHint")}
        type="text"
        autoFocus
        maxLength={FOLDER_NAME_MAX}
        value={name}
        onChange={(event) => setName(event.target.value)}
      />
      {server ? (
        <fieldset className="rail-folder-servers">
          <legend className="ui-label">
            {t("railFolder.with", { name: server.name })}
          </legend>
          {others.map((other) => (
            <Checkbox
              key={other.id}
              label={other.name}
              checked={chosen.includes(other.id)}
              onChange={(event) =>
                setChosen(
                  event.target.checked
                    ? [...chosen, other.id]
                    : chosen.filter((one) => one !== other.id),
                )
              }
            />
          ))}
        </fieldset>
      ) : null}
      <div className="flex justify-end gap-2">
        <GhostButton type="button" onClick={onClose}>
          {tc("cancel")}
        </GhostButton>
        <Button
          type="submit"
          variant="primary"
          disabled={server !== null && chosen.length === 0}
        >
          {server ? t("railFolder.create") : tc("save")}
        </Button>
      </div>
    </form>
  );
}
