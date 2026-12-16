/** The whole address, its host name stressed: a name before an `@` is
 * not where the link leads. */
export function LinkAddress({ href }: { href: string }) {
  const url = new URL(href);
  const userinfo =
    url.username || url.password
      ? `${url.username}${url.password ? `:${url.password}` : ""}@`
      : "";
  const before = `${url.protocol}//${userinfo}`;
  const after = url.href.slice(before.length + url.hostname.length);
  return (
    <p className="my-2 text-lr-muted wrap-anywhere">
      {before}
      <strong className="font-semibold text-lr-text">{url.hostname}</strong>
      {after}
    </p>
  );
}
