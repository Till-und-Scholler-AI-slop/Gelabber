import { useSession } from "../auth/session.ts";
import { AuthFrame } from "./AuthLayout.tsx";
import { NotFound, NotFoundCard } from "./NotFound.tsx";
import { WorkspaceLayout } from "./WorkspaceLayout.tsx";

/** Any path the app does not know: beside the rail for someone signed in,
 * in the frame of the sign-in for everyone else. */
export function NotFoundPage() {
  const signedIn = useSession((state) => state.user !== null);
  return signedIn ? (
    <WorkspaceLayout main={<NotFound />} />
  ) : (
    <AuthFrame>
      <NotFoundCard />
    </AuthFrame>
  );
}
