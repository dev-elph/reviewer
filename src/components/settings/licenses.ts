/**
 * The generated list of third-party licenses (`src/generated/third-party-licenses.json`, written by
 * `scripts/third-party-licenses.mjs`) and what Settings › About shows of it: each platform lists
 * only what ships in its app.
 */

/** The apps Reviewer ships as. */
export type ShippedPlatform = "macos" | "windows";

/** A package (or other code) that ships in Reviewer, as the generator writes it. */
export interface LicensedPackage {
  name: string;
  version: string;
  /** `other`: code that isn't a package of its own (SQLite, the Rust standard library). */
  ecosystem: "crate" | "npm" | "other";
  /** The apps it ships in (sorted). A crate only one target links is tagged with that one. */
  platforms: ShippedPlatform[];
  /** An SPDX license expression ("MIT OR Apache-2.0"), or "Public domain". */
  license: string;
  /** Its repository, or another page about it. */
  url: string;
  /** Its license, copyright and notice files, each pointing into `texts`. */
  files: { name: string; text: string }[];
  /** It has no license file: `files` holds the standard text of its license. */
  standardText?: boolean;
  /** Where the source code of this exact version is, for a license that asks (MPL-2.0). */
  source?: string;
  note?: string;
}

export interface ThirdPartyLicenses {
  reviewer: { license: string; copyright: string; text: string };
  packages: LicensedPackage[];
  /** Each distinct text once, by id. */
  texts: Record<string, string>;
}

/** The packages that ship in the app for `platform`, in the generated order. */
export function packagesFor(
  packages: readonly LicensedPackage[],
  platform: ShippedPlatform,
): LicensedPackage[] {
  return packages.filter((pkg) => pkg.platforms.includes(platform));
}
