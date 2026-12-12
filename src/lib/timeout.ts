/** How long a background load may take before the UI gives up and offers a retry. */
export const LOAD_TIMEOUT_MS = 30_000;

/**
 * Rejects when `promise` takes too long. A server action that was aborted (dev reload,
 * dropped connection) can otherwise stay pending forever and pin a cached "Lade…".
 */
export function withTimeout<T>(promise: Promise<T>, ms = LOAD_TIMEOUT_MS): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("Zeitüberschreitung, bitte erneut versuchen.")), ms);
    promise.then(
      (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      (error) => {
        clearTimeout(timer);
        reject(error);
      },
    );
  });
}
