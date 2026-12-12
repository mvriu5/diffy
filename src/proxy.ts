import { NextResponse, type NextRequest } from "next/server";
import { desktopAccess, desktopCookie } from "@/lib/auth/desktop";

/** Only the desktop launcher can bootstrap a window. Fail closed without it. */
export function proxy(request: NextRequest) {
  const origin = process.env.APP_URL;
  const from = request.headers.get("origin");
  if (
    !origin ||
    !/^http:\/\/127\.0\.0\.1:\d+$/.test(origin) ||
    request.headers.get("host") !== new URL(origin).host ||
    (from && from !== origin)
  ) {
    return new NextResponse(null, { status: 403 });
  }

  // The bootstrap route validates the native window's header before setting its cookie.
  if (request.nextUrl.pathname === "/auth/desktop" && request.method === "GET") {
    return NextResponse.next();
  }
  if (!desktopAccess(request.cookies.get(desktopCookie)?.value)) {
    return new NextResponse(null, { status: 403 });
  }
  return NextResponse.next();
}
