import { createContext } from "react";

/** Called before a row grows (`grows`) or shrinks because the reader pressed
 * `control` in it: the message list then stays where they read. Outside a
 * message list it does nothing. */
export const KeepPlace = createContext<
  (control: Element, grows: boolean) => void
>(() => {});
