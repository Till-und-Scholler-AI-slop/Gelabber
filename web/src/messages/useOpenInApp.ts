import { useRouter, type AnyRouter } from "@tanstack/react-router";
import { useCallback } from "react";

/** Opens a page of this app by its path; false where there is no router
 * (text drawn outside the app, as in tests). */
export function useOpenInApp(): (path: string) => boolean {
  const router = useRouter({ warn: false }) as AnyRouter | undefined;
  return useCallback(
    (path) => {
      if (!router) return false;
      const { pathname } = router.state.location;
      // A message of this conversation: no second entry of the same page.
      void router.navigate({
        href: path,
        replace: path.split(/[?#]/)[0] === pathname,
      });
      return true;
    },
    [router],
  );
}
