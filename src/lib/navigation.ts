import { createContext, useContext } from "react";

export const Navigation = createContext<{ refresh: () => Promise<void> }>({ refresh: async () => {} });
export function useRouter() {
  return useContext(Navigation);
}
