// The welcome text at the top of a server's overview (GEL-156).

import { useNavigate } from "@tanstack/react-router";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
} from "react";

import { PencilIcon } from "../components/Icons.tsx";
import { tileInitials, tileTint } from "../components/initials.ts";
import { ServerIconFace } from "../components/ServerIcon.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { useFirstSteps } from "../servers/firstSteps.ts";
import { can } from "../servers/permissions.ts";
import type { ServerDetail, Welcome as WelcomeText } from "../servers/types.ts";
import { useWelcomeCollapsed } from "../servers/welcome.ts";
import { WelcomeContent } from "./WelcomeContent.tsx";

/** The server's text; without one, the way to write it for those who may,
 * unless "Erste Schritte" offers it already. */
export function Welcome({ server }: { server: ServerDetail }) {
  const { steps } = useFirstSteps(server);
  if (server.welcome) return <Block server={server} welcome={server.welcome} />;
  return !steps && can(server, "manage_server") ? (
    <Prompt serverId={server.id} />
  ) : null;
}

function Prompt({ serverId }: { serverId: string }) {
  const t = useT(servers);
  const navigate = useNavigate();
  return (
    <Button
      size="sm"
      variant="ghost"
      className="overview-welcome-add"
      icon={<PencilIcon size={16} />}
      onClick={() =>
        void navigate({
          to: "/s/$serverId/settings",
          params: { serverId },
          hash: "server-settings-allgemein",
        })
      }
    >
      {t("welcomeText.add")}
    </Button>
  );
}

function Block({
  server,
  welcome,
}: {
  server: ServerDetail;
  welcome: WelcomeText;
}) {
  const t = useT(servers);
  const heading = useId();
  const body = useId();
  const [collapsed, toggle] = useWelcomeCollapsed(
    server.id,
    welcome.updated_at,
  );
  return (
    <section className="overview-welcome" aria-labelledby={heading}>
      <div className="overview-welcome__head">
        <span
          className="overview-welcome__picture"
          style={{ "--server-tile": tileTint(server.id) } as CSSProperties}
          aria-hidden="true"
        >
          <ServerIconFace
            url={server.icon_url}
            fallback={tileInitials(server.name)}
          />
        </span>
        <h2 id={heading}>{server.name}</h2>
        <Button
          size="sm"
          variant="ghost"
          aria-expanded={!collapsed}
          aria-controls={collapsed ? undefined : body}
          onClick={toggle}
        >
          {t(collapsed ? "welcomeText.expand" : "welcomeText.collapse")}
        </Button>
      </div>
      {collapsed ? null : (
        <Text
          // A new text starts cut off again.
          key={welcome.updated_at}
          id={body}
          server={server}
          text={welcome.text}
        />
      )}
    </section>
  );
}

/** The text, cut off at the height overview.css sets with the rest behind
 * "Mehr anzeigen". */
function Text({
  id,
  server,
  text,
}: {
  id: string;
  server: ServerDetail;
  text: string;
}) {
  const t = useT(servers);
  const box = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const [whole, setWhole] = useState(false);
  const [cut, setCut] = useState(false);
  useLayoutEffect(() => {
    if (whole || !box.current || !content.current) return;
    const outer = box.current;
    const measure = () => setCut(outer.scrollHeight > outer.clientHeight + 1);
    measure();
    // The width changes the lines, and pictures of emoji load later.
    const resized = new ResizeObserver(measure);
    resized.observe(outer);
    resized.observe(content.current);
    return () => resized.disconnect();
  }, [whole]);
  return (
    <>
      <div
        ref={box}
        id={id}
        className="overview-welcome__text"
        data-whole={whole || undefined}
        data-cut={(cut && !whole) || undefined}
        // Tab reaches a link in the part that is cut off: show it.
        onFocus={(event) => {
          const limit = event.currentTarget.getBoundingClientRect().bottom;
          if (event.target.getBoundingClientRect().bottom > limit)
            setWhole(true);
        }}
      >
        <div ref={content}>
          <WelcomeContent server={server} text={text} />
        </div>
      </div>
      {cut || whole ? (
        <button
          type="button"
          className="overview-welcome__more"
          aria-expanded={whole}
          aria-controls={id}
          onClick={() => setWhole(!whole)}
        >
          {t(whole ? "welcomeText.less" : "welcomeText.more")}
        </button>
      ) : null}
    </>
  );
}
