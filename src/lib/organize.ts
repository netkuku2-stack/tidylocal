/**
 * Small pure helpers shared by the Organize workspace and Settings. Kept
 * dependency-free so both the native app and the browser preview behave the
 * same way when deciding whether a preview row is a no-op.
 */

export interface NoChangeCandidate {
  originalName: string;
  originalPath: string;
  suggestedName: string;
  targetFolder: string;
}

export function normalizeRelativeFolder(folder: string): string {
  return folder
    .trim()
    .replace(/\\/g, "/")
    .replace(/^\/+|\/+$/g, "")
    .replace(/\/+/g, "/");
}

/** Folder of `originalPath` relative to the scanned root, or null if unknown. */
export function currentRelativeFolder(
  originalPath: string,
  root?: string | null,
): string | null {
  const path = originalPath.replace(/\\/g, "/");
  const directory = path.slice(0, path.lastIndexOf("/"));
  if (!root) return null;
  const rootPath = root.replace(/\\/g, "/").replace(/\/+$/, "");
  const lowerDir = directory.toLowerCase();
  const lowerRoot = rootPath.toLowerCase();
  if (lowerDir === lowerRoot) return "";
  if (lowerDir.startsWith(`${lowerRoot}/`)) return directory.slice(rootPath.length + 1);
  return null;
}

/**
 * True when applying this row would leave the file exactly where it is: same
 * filename and either the same folder (empty targetFolder) or the folder the
 * file already lives in. Those rows are shown as "No change" and are
 * unchecked by default.
 */
export function isNoChangeRow(
  file: NoChangeCandidate,
  root?: string | null,
): boolean {
  if (file.suggestedName.trim() !== file.originalName) return false;
  const folder = normalizeRelativeFolder(file.targetFolder);
  if (folder === "") return true;
  const current = currentRelativeFolder(file.originalPath, root);
  if (current === null) return false;
  return current.toLowerCase() === folder.toLowerCase();
}
