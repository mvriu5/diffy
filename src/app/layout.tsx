import type { Metadata } from "next";
import { Geist, Geist_Mono } from "next/font/google";
import { Suspense } from "react";
import { AppTabs } from "@/components/app-tabs";
import { HeaderSlot } from "@/components/header-slot";
import { HeaderProfile } from "@/components/header-profile";
import { Toaster } from "@/components/toaster";
import styles from "./layout.module.css";
import "./globals.css";

const geistSans = Geist({
  variable: "--font-geist-sans",
  subsets: ["latin"],
});

const geistMono = Geist_Mono({
  variable: "--font-geist-mono",
  subsets: ["latin"],
});

export const metadata: Metadata = {
  title: "Dashboard",
  description: "Persönliches Dashboard",
};

export default function RootLayout({ children }: LayoutProps<"/">) {
  return (
    <html lang="de" className={`${geistSans.variable} ${geistMono.variable}`}>
      <body>
        <Toaster>
          <header className={styles.header}>
            <div className={styles.inner}>
              <AppTabs />
              <div className={styles.end}>
                <HeaderSlot className={styles.actions} />
                <Suspense fallback={null}>
                  <HeaderProfile />
                </Suspense>
              </div>
            </div>
          </header>
          <main className={styles.main}>{children}</main>
        </Toaster>
      </body>
    </html>
  );
}
