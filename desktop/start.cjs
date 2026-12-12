// The parent holds the write end of this pipe. Also exit on a crash of the UI.
if (!process.env.GITBOARD_WINDOW_KEY || !process.env.GITBOARD_WINDOW_TOKEN ||
    !/^\d+$/.test(process.env.PORT)) {
  throw new Error("Missing Gitboard window");
}
process.stdin.once("end", () => process.exit(0));
process.stdin.resume();
process.env.HOSTNAME = "127.0.0.1";
process.env.APP_URL = "http://127.0.0.1:" + process.env.PORT;
void import("./server.js");
