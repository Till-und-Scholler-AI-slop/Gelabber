// The dialogs of the directory "Entdecken" (v0.10).

import { useRequestJoin } from "../discover/queries.ts";
import type { Listing } from "../discover/types.ts";
import { useT } from "../i18n/catalog.ts";
import { discovery } from "../i18n/catalogs/discovery.ts";
import { Modal } from "./Modal.tsx";
import { RequestJoinForm } from "./RequestJoinForm.tsx";

/** "Beitritt anfragen": the server's name and a message, under the server's
 * question if it asks one (GEL-150). */
export function RequestJoinDialog({
  listing,
  onClose,
}: {
  /** The server asked for; `null` closes the dialog. */
  listing: Listing | null;
  onClose: () => void;
}) {
  const t = useT(discovery);
  return (
    <Modal open={listing !== null} onClose={onClose} title={t("request.title")}>
      {listing ? (
        <ListingRequest
          key={listing.server_id}
          listing={listing}
          onClose={onClose}
        />
      ) : null}
    </Modal>
  );
}

function ListingRequest({
  listing,
  onClose,
}: {
  listing: Listing;
  onClose: () => void;
}) {
  const t = useT(discovery);
  const request = useRequestJoin(listing.server_id);
  return (
    <RequestJoinForm
      asks={listing}
      request={request}
      lead={<p>{t("request.lead", { name: listing.name })}</p>}
      onClose={onClose}
    />
  );
}
