import type { AlgorithmDescriptor, HashAlgorithm } from "../types";

const FALLBACK_ALGORITHM_LABELS: Readonly<Record<HashAlgorithm, string>> = {
  Blake3: "BLAKE3",
  Sha256: "SHA-256",
  Sha512: "SHA-512",
  Md5: "MD5",
  XxHash64: "xxHash64",
  XxHash3: "xxHash3",
  XxHash128: "xxHash128",
};

/** Returns the final path component (file or folder name) across POSIX and Windows separators. */
export function getBaseName(rawPath: string): string {
  const trimmed = rawPath.trim().replace(/[\\/]+$/, "");
  if (!trimmed) {
    return rawPath.trim();
  }
  const lastSep = Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\"));
  return lastSep >= 0 ? trimmed.slice(lastSep + 1) : trimmed;
}

/** Returns the parent directory portion of a path, or `""` if none exists. */
export function getParentDir(rawPath: string): string {
  const trimmed = rawPath.trim().replace(/[\\/]+$/, "");
  const lastSep = Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\"));
  if (lastSep < 0) {
    return "";
  }
  if (lastSep === 0) {
    return trimmed[0];
  }
  const parent = trimmed.slice(0, lastSep);
  if (/^[a-zA-Z]:$/.test(parent)) {
    return `${parent}\\`;
  }
  return parent;
}

/** Normalizes a filesystem path for lightweight deduplication comparisons in the UI. */
export function normalizePathKey(rawPath: string): string {
  return rawPath.trim().replace(/\\/g, "/").replace(/\/+$/, "");
}

/** Checks whether a path string looks like an absolute POSIX, Windows drive, or UNC path. */
export function isAbsoluteDiskPath(rawPath: string | null | undefined): boolean {
  if (!rawPath) {
    return false;
  }
  const trimmed = rawPath.trim();
  if (!trimmed) {
    return false;
  }
  return trimmed.startsWith("/") || trimmed.startsWith("\\\\") || /^[a-zA-Z]:[\\/]/.test(trimmed);
}

/**
 * Joins an optional root directory path with a `/`-separated relative path,
 * matching the root's native separator (`\` on Windows, `/` on POSIX).
 *
 * Falls back to `relativePath` when `rootPath` is absent or empty.
 */
export function joinFullPath(
  rootPath: string | null | undefined,
  relativePath: string | null | undefined,
): string {
  const rel = (relativePath ?? "").trim().replace(/^[\\/]+/, "");
  const root = (rootPath ?? "").trim();
  if (!root) {
    return rel;
  }
  if (!rel) {
    return root;
  }

  const useBackslash =
    root.startsWith("\\\\") || /^[a-zA-Z]:\\/.test(root) || (root.includes("\\") && !root.includes("/"));
  const sep = useBackslash ? "\\" : "/";
  const normalizedRel = useBackslash ? rel.replace(/\//g, "\\") : rel.replace(/\\/g, "/");

  if (root === "/" || /^[a-zA-Z]:[\\/]$/.test(root)) {
    return `${root.slice(0, -1)}${sep}${normalizedRel}`;
  }

  const trimmedRoot = root.replace(/[\\/]+$/, "");
  return `${trimmedRoot}${sep}${normalizedRel}`;
}

/** Formats a `HashAlgorithm` identifier using backend descriptors or a canonical fallback label. */
export function formatAlgorithmName(
  algorithm: HashAlgorithm | null | undefined,
  descriptors?: readonly AlgorithmDescriptor[],
): string {
  if (!algorithm) {
    return "";
  }
  const matched = descriptors?.find((item) => item.id === algorithm);
  if (matched) {
    return matched.name;
  }
  return FALLBACK_ALGORITHM_LABELS[algorithm] ?? algorithm;
}
