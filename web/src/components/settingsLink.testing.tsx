import type { ReactNode } from "react";

/** For tests outside a router, in place of its `Link`: a link is its address
 * (GEL-247). */
export const Link = ({
  to,
  params,
  className,
  children,
}: {
  to: string;
  params?: { area?: string };
  className?: string;
  children: ReactNode;
}) => (
  <a href={to.replace("$area", params?.area ?? "")} className={className}>
    {children}
  </a>
);
