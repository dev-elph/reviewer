import { IS_MAC } from "./platform";

/** Words of the UI that name something the OS provides; macOS strings are the app's original copy. */
export const FILE_MANAGER = IS_MAC ? "Finder" : "File Explorer";
export const SECRET_STORE = IS_MAC ? "Keychain" : "Credential Manager";
export const SECRET_STORE_LONG = IS_MAC ? "the macOS Keychain" : "Windows Credential Manager";
export const THIS_COMPUTER = IS_MAC ? "this Mac" : "this computer";
export const OS_USER = IS_MAC ? "your macOS user" : "your Windows user";
export const CODEX_CONFIG = IS_MAC ? "~/.codex/config.toml" : "%USERPROFILE%\\.codex\\config.toml";
/** The Windows installer closes every running `reviewer.exe`, agents' `--mcp` bridges included. */
export const UPDATE_ASIDE = IS_MAC
  ? ""
  : " Coding agents connected to Reviewer lose the connection: reconnect them afterwards.";
