import { useSession } from "../auth/session.ts";
import { ProfileForm } from "./ProfileForm.tsx";

/** Settings › Profil. */
export function ProfileArea() {
  const user = useSession((state) => state.user);
  // The route guard guarantees a user; the fallback keeps the type narrow.
  return user ? <ProfileForm key={user.id} user={user} /> : null;
}
