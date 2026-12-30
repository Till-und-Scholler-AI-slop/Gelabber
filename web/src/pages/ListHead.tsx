import type { ReactNode } from "react";

import { ExternalIcon } from "../components/Icons.tsx";

/** Over a list of bots or webhooks: its name, the instructions for whoever
 * writes the program, and the button that makes one. */
export function ListHead({
  title,
  docs,
  href,
  children,
}: {
  title: string;
  docs: string;
  href: string;
  children: ReactNode;
}) {
  return (
    <div className="server-list-head">
      <h3>{title}</h3>
      <a
        href={href}
        target="_blank"
        rel="noopener noreferrer"
        className="settings-link"
      >
        {docs}
        <ExternalIcon size={13} />
      </a>
      {children}
    </div>
  );
}
