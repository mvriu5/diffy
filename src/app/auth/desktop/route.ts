import { NextResponse, type NextRequest } from "next/server";
import { desktopAccess, desktopCookie } from "@/lib/auth/desktop";

export function GET(request: NextRequest) {
  const key = request.headers.get("x-gitboard-window");
  const origin = process.env.APP_URL;
  if (!key || !desktopAccess(key) || !origin || !/^http:\/\/127\.0\.0\.1:\d+$/.test(origin)
      || request.headers.get("host") !== new URL(origin).host) {
    return new Response(null, { status: 404 });
  }
  const response = NextResponse.redirect(origin + "/github", 303);
  response.headers.set("Cache-Control", "no-store");
  response.cookies.set(desktopCookie, key, { httpOnly: true, sameSite: "strict", path: "/" });
  return response;
}
