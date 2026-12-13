/**
 * CodeRabbit draws its severity badges ("Major", "Trivial"…), the icons in front of its collapsible
 * sections and its "Explain Change →" button as SVGs on its own storage. Reviewer draws them
 * itself instead: they work offline, follow the app's light or dark look and line up with the
 * text, where the SVGs would be fetched from the network on every view.
 */
import {
  FileAddedIcon,
  FileIcon,
  GearIcon,
  GitCommitIcon,
  HubotIcon,
  InfoIcon,
  ShieldCheckIcon,
  ShieldIcon,
  ShieldXIcon,
  type Icon,
} from "@primer/octicons-react";

type Asset =
  | { kind: "badge"; name: string }
  | { kind: "icon"; name: string }
  | { kind: "button"; name: string };

const ASSET =
  /^https:\/\/storage\.googleapis\.com\/coderabbit_public_assets\/([a-z0-9-]+)\/(?:[a-z0-9-]+\/)*([a-z0-9-]+?)(?:-dark)?\.svg(?:[?#].*)?$/i;

/** What a CodeRabbit image is, or null for any other image. */
export function codeRabbitAsset(src: string | undefined): Asset | null {
  const match = src ? ASSET.exec(src) : null;
  if (!match) return null;
  const [, set, name] = match;
  if (set.startsWith("review-finding-badges")) return { kind: "badge", name: name.toLowerCase() };
  if (set.startsWith("review-comment-icons")) return { kind: "icon", name: name.toLowerCase() };
  if (set.startsWith("review-stack-buttons")) return { kind: "button", name: name.toLowerCase() };
  return null;
}

const ICONS: Record<string, { icon: Icon; tone?: string }> = {
  bot: { icon: HubotIcon },
  info: { icon: InfoIcon },
  cog: { icon: GearIcon },
  "git-commit-horizontal": { icon: GitCommitIcon },
  "file-plus-corner": { icon: FileAddedIcon },
  "file-no-changes": { icon: FileIcon },
  "risk-low-16": { icon: ShieldCheckIcon, tone: "text-success" },
  "risk-normal-16": { icon: ShieldIcon, tone: "text-warning" },
  "risk-high-16": { icon: ShieldXIcon, tone: "text-danger" },
  "risk-unassessed-16": { icon: ShieldIcon },
};

/** "outside-diff" → "Outside diff". */
function words(name: string): string {
  const text = name.replace(/-\d+$/, "").replace(/-/g, " ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** A CodeRabbit image, drawn by Reviewer (see the top of this file). */
export function CodeRabbitAsset({ asset, alt }: { asset: Asset; alt?: string }) {
  if (asset.kind === "badge") {
    return (
      <span className="cr-badge" data-severity={asset.name}>
        {alt?.trim() || words(asset.name)}
      </span>
    );
  }
  if (asset.kind === "button") {
    return <span className="cr-button">{alt?.trim() || words(asset.name)}</span>;
  }
  const known = ICONS[asset.name];
  const Glyph = known?.icon ?? InfoIcon;
  return (
    <Glyph
      size={14}
      aria-label={alt || undefined}
      className={`cr-icon ${known?.tone ?? "text-muted"}`}
    />
  );
}
