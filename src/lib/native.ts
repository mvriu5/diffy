interface Reply {
  body: string;
  headers: Record<string, string>;
  status: number;
}

type Result = { Ok: Reply } | { Err: string };
declare global {
  interface Window {
    ipc: { postMessage: (json: string) => void };
    gitboardReply: (id: number, reply: Result) => void;
  }
}

let nextId = 0;
const pending = new Map<number, (reply: Result) => void>();
window.gitboardReply = (id, reply) => pending.get(id)?.(reply);

// Credentials, networking and ETag revalidation stay in the native process.
export function github(path: string, method = "GET", body?: unknown): Promise<Response> {
  const id = ++nextId;
  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => {
      pending.delete(id);
      reject(new Error("Zeitüberschreitung bei GitHub."));
    }, 60_000);
    pending.set(id, (reply) => {
      clearTimeout(timeout);
      pending.delete(id);
      if ("Err" in reply) return reject(new Error(reply.Err));
      const { body, status, headers } = reply.Ok;
      resolve(new Response(body || null, { status, headers }));
    });
    try {
      window.ipc.postMessage(JSON.stringify({ id, path, method, body: JSON.stringify(body) }));
    } catch (error) {
      clearTimeout(timeout);
      pending.delete(id);
      reject(error);
    }
  });
}

export function decodeBase64(value: string) {
  return new TextDecoder().decode(Uint8Array.from(atob(value), (char) => char.charCodeAt(0)));
}
