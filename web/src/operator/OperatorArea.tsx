// The operator area's pages: one lazy chunk (`OperatorArea` in routes.tsx).
// Each page sits in `OperatorPageFrame`.

import type { OperatorPage } from "./areas.ts";
import { AccountsPage } from "./pages/AccountsPage.tsx";
import { FeedbackPage } from "./pages/FeedbackPage.tsx";
import { InvitationsPage } from "./pages/InvitationsPage.tsx";
import { NoticePage } from "./pages/NoticePage.tsx";
import { ReportsPage } from "./pages/ReportsPage.tsx";
import { ServersPage } from "./pages/ServersPage.tsx";
import { UsagePage } from "./pages/UsagePage.tsx";
import "./operator.css";

export function OperatorArea({
  page,
  q,
  entry,
  server,
}: {
  page: OperatorPage;
  q?: string;
  /** `?entry=`: the feedback entry an operator mail links to. */
  entry?: string;
  /** `?server=`: the server whose reports Meldungen shows. */
  server?: string;
}) {
  switch (page) {
    case "servers":
      // A new `?q=` ("In Serverliste zeigen") starts the page over with
      // that search.
      return <ServersPage key={q ?? ""} q={q} />;
    case "reports":
      return <ReportsPage key={server ?? ""} server={server} />;
    case "accounts":
      // "Zum Konto" from a person's report searches for their name.
      return <AccountsPage key={q ?? ""} q={q} />;
    case "invites":
      return <InvitationsPage />;
    case "feedback":
      return <FeedbackPage entry={entry} />;
    case "usage":
      return <UsagePage />;
    case "notice":
      return <NoticePage />;
  }
}
