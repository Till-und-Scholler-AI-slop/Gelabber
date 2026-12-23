import { useReadState } from "./readState.ts";

/** Whether previews leave the messages of a server's channel out, as the
 * user has not confirmed its content warning or the server's (GEL-264);
 * `null` for a direct message. A post goes by its forum (GEL-272), as only
 * the ones the user follows have a row of their own. Not known before the
 * unread rows are there: hidden until then. */
export function useContentHidden(channelId: string | null): boolean {
  const { data } = useReadState();
  if (channelId === null) return false;
  if (!data) return true;
  return data.some(
    (row) => row.channel_id === channelId && row.content_hidden === true,
  );
}
