// The person menu while it is open (GEL-313): its entries for the person
// where it opened, under their name as the viewer sees it.

import type { RefObject } from "react";

import { RowMenu } from "../components/RowMenu.tsx";
import { useShownPerson } from "./shownPerson.ts";
import {
  usePersonEntries,
  type MenuPerson,
  type PersonPlace,
} from "./usePersonEntries.ts";

/** The menu itself, while it is open. */
export function PersonRowMenu({
  person,
  place,
  anchor,
  onClose,
}: {
  person: MenuPerson;
  place: PersonPlace;
  anchor: RefObject<HTMLElement | null>;
  onClose: () => void;
}) {
  const entries = usePersonEntries(person, place);
  const name = useShownPerson()(person).name;
  return (
    <RowMenu
      open
      onClose={onClose}
      anchor={anchor}
      label={name}
      entries={entries}
    />
  );
}
