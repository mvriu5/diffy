import { NextResponse, type NextRequest } from "next/server";
import { appOrigin } from "@/lib/auth/config";
import { cookieOptions, decodeSession, revokeToken, SESSION_COOKIE } from "@/lib/auth/session";

/** Sign-out: POST from our own page only (no logout via a foreign link or image). */
export async function POST(request: NextRequest) {
  const origin = appOrigin(request);
  const from = request.headers.get("origin");
  if (from && from !== origin && from !== new URL(request.url).origin) {
    return new NextResponse("Forbidden", { status: 403 });
  }
  const session = decodeSession(request.cookies.get(SESSION_COOKIE)?.value);
  if (session) await revokeToken(session.at);
  const response = NextResponse.redirect(`${origin}/login?signedOut=1`, 303);
  response.cookies.set(SESSION_COOKIE, "", cookieOptions(0));
  response.headers.set("Clear-Site-Data", '"cache", "storage"');
  return response;
}
