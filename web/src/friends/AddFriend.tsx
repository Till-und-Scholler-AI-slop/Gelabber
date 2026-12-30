// "Freund hinzufügen": by username or friend code.

import { useNavigate } from "@tanstack/react-router";
import { useId, useState, type FormEvent } from "react";

import { ApiError } from "../api/client.ts";
import { fieldMessage, fieldMessages } from "../auth/rules.ts";
import { normaliseUsername, validateUsername } from "../auth/username.ts";
import { notify } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { FormField } from "../components/ui/FormField.tsx";
import { Input } from "../components/ui/Input.tsx";
import { useT } from "../i18n/catalog.ts";
import { auth as authCatalog } from "../i18n/catalogs/auth.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { desktopAppLink } from "../pwa/desktopApp.ts";
import { useInstallation } from "../pwa/install.ts";
import { friendLinkPath, type FriendCode } from "./code.ts";
import { useSendFriendRequest } from "./queries.ts";
import "./friends.css";

/** The API's fields whose errors the dialog shows at its one input. */
const TARGET_FIELDS = ["username", "code"] as const;

/** `code`: from a friend link; it waits in the field to be sent. */
export function AddFriend({ code }: { code: FriendCode | undefined }) {
  const t = useT(friendsCatalog);
  const ta = useT(authCatalog);
  const id = useId();
  const navigate = useNavigate();
  const desktop = useInstallation((state) => state.desktop);
  const [target, setTarget] = useState<string>(code ?? "");
  const [error, setError] = useState<string | null>(null);
  const send = useSendFriendRequest(TARGET_FIELDS);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    const typed = target.trim();
    if (!typed) return;
    // A dash or a space is in no username. A code typed without its dash
    // goes as a username; the API reads it as a code too.
    const byCode = /[-\s]/.test(typed);
    const problem = byCode ? null : validateUsername(typed);
    setError(problem && fieldMessage("username", problem));
    if (problem) return;
    send.mutate(
      byCode ? { code: typed } : { username: normaliseUsername(typed) },
      {
        onSuccess: (answer) => {
          setTarget("");
          // Sent: a reload must not fill the link's code in again.
          if (code)
            void navigate({
              to: "/d/friends",
              search: { tab: "add" },
              replace: true,
            });
          notify(
            answer.status === "friends"
              ? t("add.friends", { name: answer.peer.name })
              : t("add.sent", { name: answer.peer.name }),
          );
        },
        onError: (err) => {
          if (!(err instanceof ApiError)) return;
          const messages = fieldMessages(err.fields);
          setError(messages.username ?? messages.code ?? null);
        },
      },
    );
  };
  return (
    <form className="friend-add" onSubmit={submit} noValidate>
      <FormField
        id={id}
        label={t("add.label")}
        hint={t("add.hint")}
        error={error}
      >
        <div className="friend-add__row">
          <Input
            id={id}
            autoFocus
            value={target}
            autoComplete="off"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            placeholder="@lena" // i18n-ok: the shape of a username
            invalid={Boolean(error)}
            onChange={(event) => {
              setTarget(event.target.value);
              setError(null);
            }}
          />
          <Button
            type="submit"
            variant="primary"
            disabled={send.isPending || !target.trim()}
          >
            {t("add.submit")}
          </Button>
        </div>
      </FormField>
      {code && desktop ? (
        // The app sends only after its own click, like this page.
        <a
          href={desktopAppLink(location.host, friendLinkPath(code))}
          className={buttonClass({ variant: "ghost", size: "sm" })}
        >
          {ta("invite.openInDesktopApp")}
        </a>
      ) : null}
    </form>
  );
}
