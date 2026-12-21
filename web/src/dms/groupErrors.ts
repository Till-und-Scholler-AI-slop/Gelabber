// What a group's dialog says when the server turns a change down (GEL-311).

import { ApiError } from "../api/client.ts";
import { apiErrorMessage, errorMessage } from "../auth/rules.ts";

/**
 * The sentence for `error`: a refused person as the server names them
 * ("Anna kann nicht hinzugefügt werden."), a full group, or the text any
 * other failure has.
 */
export function groupErrorText(error: unknown): string {
  return error instanceof ApiError
    ? apiErrorMessage(error)
    : errorMessage("internal");
}
