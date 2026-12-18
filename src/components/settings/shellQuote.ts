import { IS_MAC } from "../../lib/platform";

/**
 * Quotes a path for a shell when it needs it: POSIX single quotes on macOS; double quotes on
 * Windows, which cmd, PowerShell and Git Bash all read (a Windows path can't hold a `"`).
 */
export function shellQuote(path: string, mac: boolean = IS_MAC): string {
  if (/^[\w/.@+-]+$/.test(path)) return path;
  return mac ? `'${path.replaceAll("'", `'\\''`)}'` : `"${path}"`;
}
