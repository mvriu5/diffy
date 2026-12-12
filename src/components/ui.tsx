import type { ButtonHTMLAttributes, CSSProperties, ReactNode } from "react";
import { Tooltip } from "@base-ui/react/tooltip";
import styles from "./ui.module.css";

export type ButtonVariant = "default" | "primary" | "ghost" | "icon";
export type ButtonSize = "sm" | "md";

/** Class names of a button; also for Base UI parts that render their own button (Dialog.Close …). */
export function buttonClass({ variant = "default", size = "sm" }: { variant?: ButtonVariant; size?: ButtonSize } = {}) {
  return [styles.button, variant === "icon" ? null : styles[size], variant === "default" ? null : styles[variant]]
    .filter(Boolean)
    .join(" ");
}

export function Button({
  variant,
  size,
  className,
  type = "button",
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: ButtonVariant; size?: ButtonSize }) {
  return <button type={type} className={`${buttonClass({ variant, size })} ${className ?? ""}`} {...props} />;
}

/** Small rounded label; `dot` adds a colored dot (any CSS color). */
export function Chip({ children, dot, className }: { children: ReactNode; dot?: string; className?: string }) {
  return (
    <span className={`${styles.chip} ${className ?? ""}`}>
      {dot && <span className={styles.chipDot} style={{ "--chip-dot": dot } as CSSProperties} aria-hidden />}
      {children}
    </span>
  );
}

export function chipClass() {
  return styles.chip;
}

export function chipDotClass() {
  return styles.chipDot;
}

/** Tinted one-line notice with an icon, text and actions. */
export function Banner({
  tone = "warning",
  icon,
  children,
  actions,
}: {
  tone?: "warning" | "danger";
  icon: ReactNode;
  children: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <div className={styles.banner} data-tone={tone} role="status">
      <span className={styles.bannerIcon}>{icon}</span>
      <span className={styles.bannerText}>{children}</span>
      {actions}
    </div>
  );
}

const WIDTHS = ["92%", "78%", "85%", "64%", "88%", "70%"];

/**
 * One shimmering placeholder shape. Skeletons build the real component's layout from its
 * own class names and put Bones where text, icons, avatars and chips will appear, so
 * nothing moves when the content arrives. Height defaults to a line of small text.
 */
export function Bone({
  width = "100%",
  height = 10,
  radius,
  circle = false,
  className,
}: {
  width?: number | string;
  height?: number | string;
  radius?: number | string;
  circle?: boolean;
  className?: string;
}) {
  return (
    <span
      className={`${styles.bone} ${className ?? ""}`}
      style={{ width, height: circle ? width : height, borderRadius: circle ? "50%" : radius }}
      aria-hidden
    />
  );
}

/**
 * Shimmering bar(s) standing in for a field's text while it loads. Inside a flex row
 * (select trigger) it takes the text's place; around an input or textarea it lies on top.
 */
export function FieldSkeleton({ width = "45%", lines = 1 }: { width?: string; lines?: number }) {
  return (
    <span className={styles.fieldSkeleton} aria-hidden>
      {Array.from({ length: lines }, (_, i) => (
        <span key={i} className={styles.skeletonLine} style={{ width: lines === 1 ? width : WIDTHS[i % WIDTHS.length] }} />
      ))}
    </span>
  );
}

/** Wraps an input or textarea: shows a FieldSkeleton over it while `loading`. */
export function SkeletonField({
  loading,
  width,
  lines,
  children,
}: {
  loading: boolean;
  width?: string;
  lines?: number;
  children: ReactNode;
}) {
  return (
    <span className={styles.skeletonHost} aria-busy={loading || undefined}>
      {children}
      {loading && (
        <span className={styles.skeletonOverlay}>
          <FieldSkeleton width={width} lines={lines} />
        </span>
      )}
    </span>
  );
}

export function CloseIcon() {
  return (
    <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden>
      <path d="M4 4l8 8M12 4l-8 8" />
    </svg>
  );
}

/**
 * Tooltip around any element, also a disabled button (which gets no hover events of
 * its own). Use for supplementary hints such as why an action is unavailable.
 */
export function Tip({ content, children, side = "top" }: { content: ReactNode; children: ReactNode; side?: "top" | "bottom" | "left" | "right" }) {
  if (!content) return <>{children}</>;
  return (
    <Tooltip.Root>
      <Tooltip.Trigger delay={150} render={<span className={styles.tipTarget} />}>
        {children}
      </Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Positioner side={side} sideOffset={6} className={styles.tipPositioner}>
          <Tooltip.Popup className={styles.tip}>{content}</Tooltip.Popup>
        </Tooltip.Positioner>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

/** Friendly placeholder for a list with nothing in it. */
export function EmptyState({
  title,
  hint,
  action,
  icon = "check",
  compact = false,
}: {
  title: string;
  hint?: ReactNode;
  action?: ReactNode;
  icon?: "check" | "inbox";
  compact?: boolean;
}) {
  return (
    <div className={`${styles.empty} ${compact ? styles.emptyCompact : ""}`}>
      <span className={styles.emptyIcon} aria-hidden>
        {icon === "check" ? (
          <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round">
            <path d="M5 12.5l4.5 4.5L19 7.5" />
          </svg>
        ) : (
          <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round">
            <path d="M4 13l2.5-7h11L20 13v5H4zM4 13h5l1 2h4l1-2h5" />
          </svg>
        )}
      </span>
      <strong className={styles.emptyTitle}>{title}</strong>
      {hint && <span className={styles.emptyHint}>{hint}</span>}
      {action}
    </div>
  );
}
