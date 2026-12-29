// For tests that mock the router: spread this module over the real one.
import { createElement } from "react";

/** A plain link with the row's attributes, without the router. */
export const Link = (props: Record<string, unknown>) =>
  createElement("a", {
    href: "#channel",
    ...props,
    to: undefined,
    params: undefined,
  });

export const useNavigate = () => () => Promise.resolve();
