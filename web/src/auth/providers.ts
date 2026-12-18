import { useQuery } from "@tanstack/react-query";

import { api } from "../api/client.ts";
import { passkeysSupported } from "./passkeys.ts";
import type { AuthProvider } from "./types.ts";

/** `GET /api/auth/providers`: how this instance lets people sign in. */
type SignInOptions = {
  providers: AuthProvider[];
  /** Passkeys (GEL-262); absent from a server before v0.22. */
  passkeys?: boolean;
};

/**
 * Fixed per deployment, so it is asked once; while unknown or after a
 * failed check the auth pages look as without any provider or passkey.
 */
function useSignInOptions(): SignInOptions | undefined {
  const { data } = useQuery({
    queryKey: ["instance", "providers"],
    queryFn: ({ signal }) => api<SignInOptions>("/auth/providers", { signal }),
    staleTime: Infinity,
    retry: retryProviders,
  });
  return data;
}

/** The sign-in providers the instance offers. */
export function useAuthProviders(): AuthProvider[] {
  return useSignInOptions()?.providers ?? NONE;
}

/** Whether "Mit Passkey anmelden" fits: the instance offers passkeys and
 * this browser can use them (GEL-262). */
export function usePasskeySignIn(): boolean {
  return useSignInOptions()?.passkeys === true && passkeysSupported();
}

const NONE: AuthProvider[] = [];

/**
 * Asked again only when the session changed under the request: right after
 * a sign-out the login page asks while the logout still settles, and the
 * client drops that answer (#519).
 */
export function retryProviders(failures: number, error: unknown): boolean {
  return (
    failures < 3 && error instanceof DOMException && error.name === "AbortError"
  );
}
