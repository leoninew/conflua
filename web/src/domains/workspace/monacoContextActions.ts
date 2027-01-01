import type * as Monaco from "monaco-editor";

import { copyWorkspaceText } from "./workspaceContextMenu";
import {
  resolveWorkspaceFallback,
  type WorkspaceI18nKey,
  type WorkspaceTranslateFn,
} from "./workspaceI18n";
import { normalizeRelativePath } from "./workspacePaths";

export const MONACO_CONFLUA_CONTEXT_GROUP = "9_conflua";
export const MONACO_ACTION_COPY_PATH_AND_LINE = "conflua.copyPathAndLine";
export const MONACO_ACTION_QUOTE_LOCATION = "conflua.quoteLocationToChat";
export const MONACO_ACTION_OPEN_EXTERNAL_IDE = "conflua.openInExternalIde";

export type MonacoContextActionKey = Extract<WorkspaceI18nKey, `workspace.monaco.${string}`>;

export interface MonacoSelectionLike {
  startLineNumber: number;
  startColumn: number;
  endLineNumber: number;
  endColumn: number;
}

export interface MonacoPositionLike {
  lineNumber: number;
  column?: number;
}

export interface MonacoExternalLinePayload {
  line: number;
  column: number;
}

export interface MonacoActionEditorLike {
  addAction: (descriptor: Monaco.editor.IActionDescriptor) => Monaco.IDisposable;
  getSelection?: () => MonacoSelectionLike | null;
  getPosition?: () => MonacoPositionLike | null;
}

export function resolveMonacoActionText(
  translate: WorkspaceTranslateFn | undefined,
  key: MonacoContextActionKey,
): string {
  if (translate) {
    const translated = translate(key);
    if (translated && translated !== key) {
      return translated;
    }
  }
  return resolveWorkspaceFallback(key);
}

export function formatMonacoLocationReference(
  rawPath: string,
  selection?: MonacoSelectionLike | null,
  position?: MonacoPositionLike | null,
): string {
  const path = normalizeRelativePath(rawPath.trim()).replace(/\/+$/, "");
  if (!path) {
    return "";
  }

  if (
    selection &&
    Number.isFinite(selection.startLineNumber) &&
    Number.isFinite(selection.endLineNumber)
  ) {
    const isForward =
      selection.endLineNumber > selection.startLineNumber ||
      (selection.endLineNumber === selection.startLineNumber &&
        selection.endColumn >= selection.startColumn);
    const startLine = Math.floor(isForward ? selection.startLineNumber : selection.endLineNumber);
    let endLine = Math.floor(isForward ? selection.endLineNumber : selection.startLineNumber);
    const endColumn = Math.floor(isForward ? selection.endColumn : selection.startColumn);
    if (startLine >= 1 && endLine >= startLine) {
      if (endLine > startLine && endColumn === 1) {
        endLine -= 1;
      }
      if (endLine > startLine) {
        return `${path}#L${startLine}-L${endLine}`;
      }
      return `${path}:${startLine}`;
    }
  }

  if (position && Number.isFinite(position.lineNumber)) {
    const line = Math.floor(position.lineNumber);
    if (line >= 1) {
      return `${path}:${line}`;
    }
  }

  return path;
}

export function resolveMonacoCursorTarget(editor: {
  getPosition?: () => MonacoPositionLike | null;
  getSelection?: () => MonacoSelectionLike | null;
}): MonacoExternalLinePayload {
  const position = editor.getPosition?.();
  if (position && Number.isFinite(position.lineNumber) && Math.floor(position.lineNumber) >= 1) {
    const rawColumn = position.column;
    const column =
      typeof rawColumn === "number" && Number.isFinite(rawColumn)
        ? Math.max(1, Math.floor(rawColumn))
        : 1;
    return { line: Math.floor(position.lineNumber), column };
  }
  const selection = editor.getSelection?.();
  if (
    selection &&
    Number.isFinite(selection.startLineNumber) &&
    Math.floor(selection.startLineNumber) >= 1
  ) {
    const rawColumn = selection.startColumn;
    const column =
      typeof rawColumn === "number" && Number.isFinite(rawColumn)
        ? Math.max(1, Math.floor(rawColumn))
        : 1;
    return { line: Math.floor(selection.startLineNumber), column };
  }
  return { line: 1, column: 1 };
}

export interface RegisterMonacoContextActionsOptions {
  path: string;
  canQuoteToChat?: boolean;
  canOpenExternalIde?: boolean;
  externalIdeLabel?: string;
  translate?: WorkspaceTranslateFn;
  onCopyLocation?: (location: string) => void | Promise<void>;
  onQuoteLocation?: (location: string) => void;
  onOpenExternalIde?: (payload: MonacoExternalLinePayload) => void;
}

/**
 * Extends Monaco's built-in context menu with read-only Conflua collaboration actions
 * via `editor.addAction`. Callers must dispose the returned handles before re-registering
 * or unmounting the editor.
 */
export function registerMonacoContextActions(
  editor: MonacoActionEditorLike,
  options: RegisterMonacoContextActionsOptions,
): Monaco.IDisposable[] {
  const disposables: Monaco.IDisposable[] = [];
  const copyLocation = options.onCopyLocation ?? copyWorkspaceText;

  disposables.push(
    editor.addAction({
      id: MONACO_ACTION_COPY_PATH_AND_LINE,
      label: resolveMonacoActionText(options.translate, "workspace.monaco.copyPathAndLine"),
      contextMenuGroupId: MONACO_CONFLUA_CONTEXT_GROUP,
      contextMenuOrder: 1,
      run(ed) {
        const ref = formatMonacoLocationReference(
          options.path,
          ed.getSelection?.(),
          ed.getPosition?.(),
        );
        if (!ref) {
          return;
        }
        return copyLocation(ref);
      },
    }),
  );

  if (options.canQuoteToChat) {
    disposables.push(
      editor.addAction({
        id: MONACO_ACTION_QUOTE_LOCATION,
        label: resolveMonacoActionText(options.translate, "workspace.monaco.quoteLocation"),
        contextMenuGroupId: MONACO_CONFLUA_CONTEXT_GROUP,
        contextMenuOrder: 2,
        run(ed) {
          const ref = formatMonacoLocationReference(
            options.path,
            ed.getSelection?.(),
            ed.getPosition?.(),
          );
          if (!ref) {
            return;
          }
          // Emit the unquoted location so RoomPage.handleQuoteWorkspacePath wraps it in backticks once.
          options.onQuoteLocation?.(ref);
        },
      }),
    );
  }

  if (options.canOpenExternalIde) {
    disposables.push(
      editor.addAction({
        id: MONACO_ACTION_OPEN_EXTERNAL_IDE,
        label:
          options.externalIdeLabel?.trim() ||
          resolveMonacoActionText(options.translate, "workspace.monaco.openExternalIdeAtLine"),
        contextMenuGroupId: MONACO_CONFLUA_CONTEXT_GROUP,
        contextMenuOrder: 3,
        run(ed) {
          options.onOpenExternalIde?.(resolveMonacoCursorTarget(ed));
        },
      }),
    );
  }

  return disposables;
}
