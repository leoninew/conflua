export const WORKTREE_NAME_MAX_LENGTH = 48;

const WORKTREE_NAME_PATTERN = /^[a-z0-9](?:[a-z0-9_-]{0,46}[a-z0-9])?$/;
const WORKTREE_BASE_BRANCH_FORBIDDEN_PATTERN = /[\s~^:?*[\\]/;
const ASCII_TOKEN_PATTERN = /[a-z0-9]+/g;
const WINDOWS_RESERVED_NAMES = new Set([
  "con",
  "prn",
  "aux",
  "nul",
  ...Array.from({ length: 9 }, (_, index) => `com${index + 1}`),
  ...Array.from({ length: 9 }, (_, index) => `lpt${index + 1}`),
]);

export function normalizeWorktreeNameInput(value: string): string {
  return value.trim().toLowerCase();
}

export function validateWorktreeName(value: string): string | undefined {
  const normalized = normalizeWorktreeNameInput(value);
  if (!normalized) {
    return undefined;
  }
  if (WINDOWS_RESERVED_NAMES.has(normalized)) {
    return "validation.worktreeNameReserved";
  }
  if (normalized.length > WORKTREE_NAME_MAX_LENGTH || !WORKTREE_NAME_PATTERN.test(normalized)) {
    return "validation.worktreeName";
  }
  return undefined;
}

export function deriveWorktreeSlug(channelName: string, now = new Date()): string {
  const tokens = channelName.toLowerCase().match(ASCII_TOKEN_PATTERN) ?? [];
  const joined = tokens
    .join("-")
    .slice(0, WORKTREE_NAME_MAX_LENGTH)
    .replace(/[-_]+$/g, "");
  if (joined && !WINDOWS_RESERVED_NAMES.has(joined) && WORKTREE_NAME_PATTERN.test(joined)) {
    return joined;
  }
  const month = String(now.getUTCMonth() + 1).padStart(2, "0");
  const day = String(now.getUTCDate()).padStart(2, "0");
  return `wt-${month}${day}-1`;
}

function hasControlCharacter(value: string): boolean {
  for (let index = 0; index < value.length; index++) {
    const code = value.charCodeAt(index);
    if (code <= 0x1f || code === 0x7f) {
      return true;
    }
  }
  return false;
}

export function validateWorktreeBaseBranch(value: string): string | undefined {
  const normalized = value.trim();
  if (!normalized) {
    return undefined;
  }
  if (
    hasControlCharacter(normalized) ||
    WORKTREE_BASE_BRANCH_FORBIDDEN_PATTERN.test(normalized) ||
    normalized.startsWith("-") ||
    normalized === "@" ||
    normalized.includes("..") ||
    normalized.includes("@{") ||
    normalized.includes("//") ||
    normalized.startsWith("/") ||
    normalized.endsWith("/") ||
    normalized.endsWith(".")
  ) {
    return "validation.worktreeBaseBranch";
  }
  for (const segment of normalized.split("/")) {
    if (!segment || segment.startsWith(".") || segment.endsWith(".") || segment.endsWith(".lock")) {
      return "validation.worktreeBaseBranch";
    }
  }
  return undefined;
}

export function previewWorktreeBranchName(
  channelName: string,
  worktreeName: string,
  now = new Date(),
): string {
  const explicit = normalizeWorktreeNameInput(worktreeName);
  const slug = explicit || deriveWorktreeSlug(channelName, now);
  return `conflua/${slug}`;
}

export function previewSiblingWorktreePath(
  workspacePath: string | undefined,
  channelName: string,
  worktreeName: string,
  now = new Date(),
): string | undefined {
  const raw = workspacePath?.trim();
  if (!raw) {
    return undefined;
  }
  const normalized = raw.replace(/\\/g, "/").replace(/\/+$/g, "");
  if (normalized.startsWith("//")) {
    const segments = normalized.slice(2).split("/").filter(Boolean);
    if (segments.length <= 2) {
      return undefined;
    }
  }
  const slashIndex = normalized.lastIndexOf("/");
  if (slashIndex < 0) {
    return undefined;
  }
  const parent = normalized.slice(0, slashIndex);
  const repoName = normalized.slice(slashIndex + 1);
  if (!repoName || (!parent && !normalized.startsWith("/"))) {
    return undefined;
  }
  const explicit = normalizeWorktreeNameInput(worktreeName);
  const slug = explicit || deriveWorktreeSlug(channelName, now);
  return parent ? `${parent}/${repoName}-${slug}` : `/${repoName}-${slug}`;
}
