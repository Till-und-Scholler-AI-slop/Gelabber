import { useSession } from "./store.ts";
import type { User } from "./types.ts";
import { fakeUser } from "./user.testing.ts";

/** For tests: this device is signed in as `fakeUser(id, name, patch)`. */
export const signIn = (id: string, name: string, patch?: Partial<User>) =>
  useSession.setState({
    status: "authenticated",
    user: fakeUser(id, name, patch),
  });
