import clsx from "clsx";
import type { ReactNode } from "react";

/** A small action on a draft's or a note's card. */
export function CardButton({
  danger = false,
  destructive = false,
  title,
  onClick,
  children,
}: {
  /** Armed: the next click deletes. */
  danger?: boolean;
  /** It deletes: red. */
  destructive?: boolean;
  title?: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      title={title}
      onClick={(event) => {
        event.stopPropagation();
        onClick();
      }}
      className={clsx(
        "h-6 rounded px-1.5 text-xs font-medium",
        danger
          ? "bg-danger/15 text-danger"
          : destructive
            ? "text-danger hover:bg-danger/10"
            : "text-muted hover:bg-fg/10 hover:text-fg",
      )}
    >
      {children}
    </button>
  );
}
