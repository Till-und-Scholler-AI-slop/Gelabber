import { useVoice } from "./session.ts";
import { useMediaSettings } from "./settings.ts";
import { StreamProfileFields } from "./StreamProfileFields.tsx";
import "./room.css";

/** Resolution and frame rate of the own Live, as they are set: in its menu
 * and at the hint on its picture. */
export function LiveQuality() {
  const live = useVoice((s) => s.sharing);
  const profile = useMediaSettings((s) => s.screenProfile);
  const apply = useMediaSettings((s) => s.screenProfileApply);
  const patch = useMediaSettings((s) => s.patch);
  return (
    <StreamProfileFields
      kind="screen"
      name="live-menu-profile"
      value={profile}
      apply={live ? apply : "idle"}
      onChange={(screenProfile) => patch({ screenProfile })}
    />
  );
}
