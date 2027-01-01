import { ApiError } from "../api/client.ts";
import { apiErrorMessage, errorMessage } from "./rules.ts";

/**
 * The sentence for whatever a request failed with: what the server's answer
 * says (a refused person by name, a server fault with its reference), or
 * the text for a fault of our own.
 */
export function errorText(error: unknown): string {
  return error instanceof ApiError
    ? apiErrorMessage(error)
    : errorMessage("internal");
}
