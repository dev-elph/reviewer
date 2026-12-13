/**
 * The registered repositories, as a page of their own (the sidebar's Repositories button): open
 * one, open it in Finder, the terminal or the editor, remove it, or add another (⌘O).
 */
import type { ReactNode } from "react";
import type { Repository, RepositoryId } from "../../lib/core";
import { RepositoriesTab } from "./RepositoriesTab";
import { TitleBarContent } from "../titleBar";

export function RepositoriesView({
  repositories,
  banner,
  adding,
  onAdd,
  onOpen,
  onRemove,
  onError,
}: {
  repositories: Repository[];
  banner?: ReactNode;
  adding: boolean;
  onAdd: () => void;
  onOpen: (id: RepositoryId) => void;
  onRemove: (repository: Repository) => void;
  onError: (error: unknown) => void;
}) {
  return (
    <div className="flex h-full flex-col">
      <TitleBarContent className="gap-3">
        <h1 className="text-base font-semibold">Repositories</h1>
      </TitleBarContent>
      {banner}
      <div className="page-scroll flex-1">
        <div className="mx-auto max-w-4xl px-6 py-5">
          <RepositoriesTab
            repositories={repositories}
            adding={adding}
            onAdd={onAdd}
            onOpen={onOpen}
            onRemove={onRemove}
            onError={onError}
          />
        </div>
      </div>
    </div>
  );
}
