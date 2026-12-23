// A person in a message (GEL-313): their name, their picture and an
// @mention open the profile on a click or Enter, and the person menu as
// `usePersonMenu` says.

import { useContext, type ReactNode } from "react";

import { OpenProfile } from "../components/messagePaneContext.ts";
import { PanePersonPlace, type PanePlace } from "./panePlace.ts";
import type { MenuPerson } from "./usePersonEntries.ts";
import { usePersonMenu } from "./usePersonMenu.tsx";

/** Text selected with the pointer that ended on the element: that press
 * was to select, not to open. */
function selecting(): boolean {
  return (globalThis.getSelection?.()?.toString() ?? "") !== "";
}

/**
 * A person in a message (its author, their picture, an @mention): a click
 * or Enter opens their profile, the menu opens as `usePersonMenu` says.
 * The name is a button inside the message, reached from it with the keys
 * of the list; the picture is no stop of its own (`picture`). Outside a
 * message pane, for a deleted account and for a webhook, it is the plain
 * text.
 */
export function PersonButton({
  person,
  known,
  picture = false,
  className,
  children,
}: {
  person: MenuPerson;
  /** What the profile shows at once, for someone who is no member. */
  known?: { avatar_url: string | null };
  picture?: boolean;
  className?: string;
  children: ReactNode;
}) {
  const openProfile = useContext(OpenProfile);
  const place = useContext(PanePersonPlace);
  if (!openProfile || !place || person.deleted || person.webhook)
    return <span className={className}>{children}</span>;
  return (
    <LivePersonButton
      person={person}
      picture={picture}
      className={className}
      open={() =>
        openProfile(person.id, {
          name: person.name,
          avatar_url: known?.avatar_url ?? null,
        })
      }
      place={place}
    >
      {children}
    </LivePersonButton>
  );
}

function LivePersonButton({
  person,
  picture,
  className,
  open,
  place,
  children,
}: {
  person: MenuPerson;
  picture: boolean;
  className: string | undefined;
  open: () => void;
  place: PanePlace;
  children: ReactNode;
}) {
  const menu = usePersonMenu(person, { ...place, openProfile: open });
  return (
    <>
      <span
        data-person=""
        className={`lr-person${className ? ` ${className}` : ""}`}
        {...(picture
          ? { "aria-hidden": true }
          : { role: "button", tabIndex: -1, "aria-haspopup": "dialog" })}
        {...menu.trigger}
        onClick={(event) => {
          // A press in the menu, drawn elsewhere, is no press on the name.
          if (!event.currentTarget.contains(event.target as Node)) return;
          if (selecting()) return;
          event.stopPropagation();
          open();
        }}
        onKeyDown={(event) => {
          menu.trigger.onKeyDown?.(event);
          if (event.defaultPrevented) return;
          if (event.key !== "Enter" && event.key !== " ") return;
          event.preventDefault();
          event.stopPropagation();
          open();
        }}
      >
        {children}
      </span>
      {menu.menu}
    </>
  );
}
