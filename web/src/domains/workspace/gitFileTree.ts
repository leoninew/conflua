import { normalizeRelativePath } from "./workspacePaths";

export type GitChangedFileLike = {
  path: string;
  oldPath?: string | null;
  status: string;
  insertions: number | null;
  deletions: number | null;
  isBinary?: boolean;
};

export type GitFileTreeDirNode<T extends GitChangedFileLike = GitChangedFileLike> = {
  kind: "dir";
  path: string;
  name: string;
  depth: number;
  fileCount: number;
  insertions: number;
  deletions: number;
  children: Array<GitFileTreeNode<T>>;
};

export type GitFileTreeFileNode<T extends GitChangedFileLike = GitChangedFileLike> = {
  kind: "file";
  path: string;
  name: string;
  parentPath: string;
  depth: number;
  file: T;
};

export type GitFileTreeNode<T extends GitChangedFileLike = GitChangedFileLike> =
  GitFileTreeDirNode<T> | GitFileTreeFileNode<T>;

export type GitFileTreeFlatItem<T extends GitChangedFileLike = GitChangedFileLike> =
  | {
      kind: "dir";
      key: string;
      path: string;
      name: string;
      depth: number;
      fileCount: number;
      insertions: number;
      deletions: number;
      expanded: boolean;
      node: GitFileTreeDirNode<T>;
    }
  | {
      kind: "file";
      key: string;
      path: string;
      name: string;
      parentPath: string;
      depth: number;
      file: T;
      node: GitFileTreeFileNode<T>;
    };

export type GitFileTreeResult<T extends GitChangedFileLike = GitChangedFileLike> = {
  nodes: Array<GitFileTreeNode<T>>;
  filteredFiles: T[];
  defaultExpandedPaths: string[];
  totalCount: number;
  matchedCount: number;
  dirCount: number;
  stats: {
    insertions: number;
    deletions: number;
  };
};

type RawFileItem<T extends GitChangedFileLike> = {
  name: string;
  path: string;
  parentPath: string;
  file: T;
};

type RawDirNode<T extends GitChangedFileLike> = {
  name: string;
  path: string;
  dirs: Map<string, RawDirNode<T>>;
  files: Array<RawFileItem<T>>;
};

function sanitizePathSegments(rawPath: string): string[] {
  const normalized = normalizeRelativePath(rawPath.trim());
  if (!normalized) {
    return [];
  }
  return normalized.split("/").filter((segment) => segment.length > 0 && segment !== ".");
}

function compareNames(a: string, b: string): number {
  const lowerA = a.toLowerCase();
  const lowerB = b.toLowerCase();
  if (lowerA !== lowerB) {
    return lowerA < lowerB ? -1 : 1;
  }
  if (a !== b) {
    return a < b ? -1 : 1;
  }
  return 0;
}

function safeLineStat(value: number | null | undefined): number {
  return typeof value === "number" && Number.isFinite(value) && value > 0 ? value : 0;
}

function compactDirNode<T extends GitChangedFileLike>(node: RawDirNode<T>): RawDirNode<T> {
  let current = node;
  let compactedName = current.name;

  while (current.files.length === 0 && current.dirs.size === 1) {
    const onlyChild = current.dirs.values().next().value;
    if (!onlyChild) {
      break;
    }
    compactedName = `${compactedName}/${onlyChild.name}`;
    current = onlyChild;
  }

  const nextDirs = new Map<string, RawDirNode<T>>();
  for (const child of current.dirs.values()) {
    const compactedChild = compactDirNode(child);
    nextDirs.set(compactedChild.path, compactedChild);
  }

  return {
    name: compactedName,
    path: current.path,
    dirs: nextDirs,
    files: current.files,
  };
}

function buildSortedChildren<T extends GitChangedFileLike>(
  dir: RawDirNode<T>,
  depth: number,
  defaultExpandedPaths: string[],
  filteredFiles: T[],
): {
  children: Array<GitFileTreeNode<T>>;
  fileCount: number;
  insertions: number;
  deletions: number;
} {
  const sortedDirs = Array.from(dir.dirs.values()).sort((a, b) => compareNames(a.name, b.name));
  const sortedFiles = [...dir.files].sort((a, b) => compareNames(a.name, b.name));

  const children: Array<GitFileTreeNode<T>> = [];
  let fileCount = 0;
  let insertions = 0;
  let deletions = 0;

  for (const childDir of sortedDirs) {
    defaultExpandedPaths.push(childDir.path);
    const sub = buildSortedChildren(childDir, depth + 1, defaultExpandedPaths, filteredFiles);
    children.push({
      kind: "dir",
      path: childDir.path,
      name: childDir.name,
      depth,
      fileCount: sub.fileCount,
      insertions: sub.insertions,
      deletions: sub.deletions,
      children: sub.children,
    });
    fileCount += sub.fileCount;
    insertions += sub.insertions;
    deletions += sub.deletions;
  }

  for (const item of sortedFiles) {
    children.push({
      kind: "file",
      path: item.path,
      name: item.name,
      parentPath: item.parentPath,
      depth,
      file: item.file,
    });
    filteredFiles.push(item.file);
    fileCount += 1;
    insertions += safeLineStat(item.file.insertions);
    deletions += safeLineStat(item.file.deletions);
  }

  return { children, fileCount, insertions, deletions };
}

export function buildGitChangedFileTree<T extends GitChangedFileLike>(
  files: readonly T[],
  filterQuery = "",
): GitFileTreeResult<T> {
  const query = filterQuery.trim().toLowerCase();
  const root: RawDirNode<T> = {
    name: "",
    path: "",
    dirs: new Map(),
    files: [],
  };

  let totalCount = 0;

  for (const file of files) {
    const segments = sanitizePathSegments(file.path);
    if (segments.length === 0) {
      continue;
    }
    totalCount += 1;

    const normalizedPath = segments.join("/");
    if (query) {
      const normalizedOldPath = file.oldPath ? sanitizePathSegments(file.oldPath).join("/") : "";
      const pathMatched = normalizedPath.toLowerCase().includes(query);
      const oldPathMatched = normalizedOldPath.toLowerCase().includes(query);
      if (!pathMatched && !oldPathMatched) {
        continue;
      }
    }

    let current = root;
    const dirSegments = segments.slice(0, -1);
    let prefix = "";

    for (const dirName of dirSegments) {
      prefix = prefix ? `${prefix}/${dirName}` : dirName;
      let nextDir = current.dirs.get(dirName);
      if (!nextDir) {
        nextDir = {
          name: dirName,
          path: prefix,
          dirs: new Map(),
          files: [],
        };
        current.dirs.set(dirName, nextDir);
      }
      current = nextDir;
    }

    const fileName = segments[segments.length - 1]!;
    current.files.push({
      name: fileName,
      path: normalizedPath,
      parentPath: prefix,
      file,
    });
  }

  const compactedRoot: RawDirNode<T> = {
    name: "",
    path: "",
    dirs: new Map(),
    files: root.files,
  };
  for (const childDir of root.dirs.values()) {
    const compacted = compactDirNode(childDir);
    compactedRoot.dirs.set(compacted.path, compacted);
  }

  const defaultExpandedPaths: string[] = [];
  const filteredFiles: T[] = [];
  const built = buildSortedChildren(compactedRoot, 0, defaultExpandedPaths, filteredFiles);

  return {
    nodes: built.children,
    filteredFiles,
    defaultExpandedPaths,
    totalCount,
    matchedCount: built.fileCount,
    dirCount: defaultExpandedPaths.length,
    stats: {
      insertions: built.insertions,
      deletions: built.deletions,
    },
  };
}

export function flattenGitChangedFileTree<T extends GitChangedFileLike>(
  nodes: readonly GitFileTreeNode<T>[],
  expandedPaths: ReadonlySet<string>,
): Array<GitFileTreeFlatItem<T>> {
  const result: Array<GitFileTreeFlatItem<T>> = [];

  function walk(list: readonly GitFileTreeNode<T>[]): void {
    for (const node of list) {
      if (node.kind === "dir") {
        const expanded = expandedPaths.has(node.path);
        result.push({
          kind: "dir",
          key: `dir:${node.path}`,
          path: node.path,
          name: node.name,
          depth: node.depth,
          fileCount: node.fileCount,
          insertions: node.insertions,
          deletions: node.deletions,
          expanded,
          node,
        });
        if (expanded) {
          walk(node.children);
        }
      } else {
        result.push({
          kind: "file",
          key: `file:${node.path}`,
          path: node.path,
          name: node.name,
          parentPath: node.parentPath,
          depth: node.depth,
          file: node.file,
          node,
        });
      }
    }
  }

  walk(nodes);
  return result;
}
