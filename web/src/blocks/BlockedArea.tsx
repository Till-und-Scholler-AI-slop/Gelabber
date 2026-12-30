// Settings › Privatsphäre, "Blockiert" (#565): whom the user blocks, each with
// "Blockierung aufheben" (no question: it can be undone at once).

import { ActionRow } from "../components/ActionRow.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { Button } from "../components/ui/Button.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import { useT } from "../i18n/catalog.ts";
import { blocks as blocksCatalog } from "../i18n/catalogs/blocks.ts";
import { formatDate } from "../i18n/format.ts";
import { useBlocks, useUnblock } from "./queries.ts";
import type { BlockedUser } from "./types.ts";

export function BlockedPeople() {
  const t = useT(blocksCatalog);
  const query = useBlocks();
  if (!query.data)
    return query.isError ? (
      <LoadError
        message={t("area.loadFailed")}
        pending={query.isFetching}
        onRetry={() => void query.refetch()}
      />
    ) : (
      <SkeletonRows count={1} />
    );
  if (query.data.length === 0)
    return <p className="setting-hint">{t("area.empty")}</p>;
  return (
    <ul>
      {query.data.map((person) => (
        <BlockedRow key={person.id} person={person} />
      ))}
    </ul>
  );
}

function BlockedRow({ person }: { person: BlockedUser }) {
  const t = useT(blocksCatalog);
  const unblock = useUnblock();
  return (
    <ActionRow
      title={person.name}
      hint={t("area.since", { date: formatDate(person.created_at) })}
      action={(describedBy) => (
        <Button
          size="sm"
          aria-describedby={describedBy}
          disabled={unblock.isPending}
          onClick={() => unblock.mutate(person)}
        >
          {t("action.unblock")}
        </Button>
      )}
    />
  );
}
