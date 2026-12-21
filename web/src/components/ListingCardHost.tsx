import { useEffect, useState } from "react";

import { ApiError } from "../api/client.ts";
import { useDirectoryStatus, useListing } from "../discover/queries.ts";
import type { Listing } from "../discover/types.ts";
import { useT } from "../i18n/catalog.ts";
import { discovery } from "../i18n/catalogs/discovery.ts";
import { DiscoverRow } from "../pages/DiscoverPage.tsx";
import { closeListingCard, useListingCardTarget } from "../people/requests.ts";
import { openReport } from "../reports/reportTarget.ts";
import { RequestJoinDialog } from "./DirectoryDialogs.tsx";
import { LoadError } from "./LoadError.tsx";
import { Modal } from "./Modal.tsx";
import { SkeletonRows } from "./ui/Skeleton.tsx";

/** The listing behind a clicked server tag (GEL-98), as Entdecken shows it
 * and with the same buttons. Mounted once in the app shell. */
export function ListingCardHost() {
  const t = useT(discovery);
  const serverId = useListingCardTarget((state) => state.serverId);
  useEffect(() => closeListingCard, []);
  return (
    <Modal
      open={serverId !== null}
      onClose={closeListingCard}
      title={t("card.title")}
    >
      {serverId ? <ListingCard key={serverId} serverId={serverId} /> : null}
    </Modal>
  );
}

function ListingCard({ serverId }: { serverId: string }) {
  const t = useT(discovery);
  const { data, error, isFetching, refetch } = useListing(serverId);
  const languages = useDirectoryStatus().data?.languages ?? [];
  const [requesting, setRequesting] = useState<Listing | null>(null);
  // Taken out of the directory meanwhile, or not for this viewer: also when
  // an earlier answer is still there.
  if (error instanceof ApiError && error.status === 404)
    return <p className="discover-empty">{t("card.unavailable")}</p>;
  if (!data)
    return error ? (
      <LoadError
        message={t("card.loadFailed")}
        pending={isFetching}
        onRetry={() => void refetch()}
      />
    ) : (
      <SkeletonRows count={1} />
    );
  return (
    <>
      <ul className="discover-list discover-list--card">
        <DiscoverRow
          listing={data}
          languages={languages}
          onRequest={setRequesting}
          onReport={(reported) =>
            openReport({
              kind: "server",
              id: reported.server_id,
              name: reported.name,
            })
          }
          onLeave={closeListingCard}
        />
      </ul>
      <RequestJoinDialog
        listing={requesting}
        onClose={() => setRequesting(null)}
      />
    </>
  );
}
