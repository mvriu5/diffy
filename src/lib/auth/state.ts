import "server-only";
import { getAuth } from "./context";
import { stateFor } from "./user-state";

/** The current user's named store (see user-state.ts). */
export async function userState<T>(name: string, init: () => T): Promise<T> {
  return stateFor(await getAuth(), name, init);
}
