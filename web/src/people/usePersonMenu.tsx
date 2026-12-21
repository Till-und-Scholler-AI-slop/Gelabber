// The person menu (GEL-313), one for every place a person shows: a right
// click, a held finger, Umschalt+F10 or the context-menu key opens it.

import type { KeyboardEvent, MouseEvent } from "react";

import { isMenuKey, useRowMenu } from "../components/rowMenuTrigger.ts";
import type { HoldHandlers } from "../components/useHoldMenu.ts";
import { PersonRowMenu } from "./PersonRowMenu.tsx";
import type { MenuPerson, PersonPlace } from "./usePersonEntries.ts";

/**
 * The person menu of one element: `trigger` goes on it (right click, held
 * finger, the menu keys), `menu` beside it. A deleted account has none.
 * The events stop at the element, so a message's own menu does not open
 * as well.
 */
export function usePersonMenu(person: MenuPerson, place: PersonPlace) {
  const menu = useRowMenu();
  const trigger: HoldHandlers & {
    onContextMenu?: (event: MouseEvent<HTMLElement>) => void;
    onKeyDown?: (event: KeyboardEvent<HTMLElement>) => void;
  } = person.deleted
    ? {}
    : {
        onContextMenu: (event: MouseEvent<HTMLElement>) => {
          event.preventDefault();
          event.stopPropagation();
          menu.show(event.currentTarget);
        },
        onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
          if (!isMenuKey(event)) return;
          event.preventDefault();
          event.stopPropagation();
          menu.show(event.currentTarget);
        },
        ...menu.hold,
      };
  return {
    trigger,
    open: menu.open,
    show: menu.show,
    menu: menu.open ? (
      <PersonRowMenu
        person={person}
        place={place}
        anchor={menu.anchor}
        onClose={menu.close}
      />
    ) : null,
  };
}
