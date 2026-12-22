import { useSession } from "../auth/session.ts";
import { BadgeOverview } from "../components/ProfileBadges.tsx";
import { FriendCodeCard } from "../friends/FriendCodeCard.tsx";
import { ProfileForm } from "./ProfileForm.tsx";
import { ServerTagSetting } from "./ServerTagSetting.tsx";
import "./settings.css";

/**
 * Settings area "Profil": name, picture and the whole profile card on one
 * page, next to the card's live preview, then the friend code and the badges
 * there are.
 */
export function ProfileArea() {
  const user = useSession((state) => state.user);
  // The route guard guarantees a user; the fallback keeps the type narrow.
  if (!user) return null;
  return (
    <>
      <ProfileForm key={user.id} user={user} />
      <ServerTagSetting />
      <FriendCodeCard />
      <BadgeOverview />
    </>
  );
}
