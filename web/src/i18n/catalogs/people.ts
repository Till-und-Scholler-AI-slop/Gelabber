// A person wherever their name appears (GEL-313): the person menu, the
// nickname only the viewer sees, and the profile's friend menu.
import { defineCatalog } from "../catalog.ts";

export const people = defineCatalog(
  "people",
  {
    "menu.profile": "Profil",
    "menu.mention": "Erwähnen",
    "menu.withdraw": "Anfrage zurückziehen",
    "menu.removeFriend": "Freund entfernen",
    "menu.setNickname": "Spitzname festlegen",
    "menu.removeNickname": "Spitzname entfernen",
    "nickname.title": "Spitzname für {name}",
    "nickname.label": "Spitzname",
    "nickname.hint": "Nur du siehst ihn. Höchstens {max} Zeichen.",
    "nickname.empty": "Gib einen Spitznamen ein.",
    "nickname.long": "Höchstens {max} Zeichen.",
    "nickname.control": "Der Spitzname darf keine Steuerzeichen enthalten.",
    "nickname.failed": "Der Spitzname wurde nicht gespeichert.",
    "nickname.removeFailed": "Der Spitzname wurde nicht entfernt.",
    "friend.menuLabel": "Freundschaft mit {name}",
  },
  {
    "menu.profile": "Profile",
    "menu.mention": "Mention",
    "menu.withdraw": "Withdraw request",
    "menu.removeFriend": "Remove friend",
    "menu.setNickname": "Set nickname",
    "menu.removeNickname": "Remove nickname",
    "nickname.title": "Nickname for {name}",
    "nickname.label": "Nickname",
    "nickname.hint": "Only you see it. At most {max} characters.",
    "nickname.empty": "Enter a nickname.",
    "nickname.long": "At most {max} characters.",
    "nickname.control": "The nickname can’t contain control characters.",
    "nickname.failed": "The nickname wasn’t saved.",
    "nickname.removeFailed": "The nickname wasn’t removed.",
    "friend.menuLabel": "Friendship with {name}",
  },
);
