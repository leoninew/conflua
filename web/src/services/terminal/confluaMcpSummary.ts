import type {
  ConfluaMcpSummary,
  ConfluaMcpSummaryFieldValue,
} from "@/services/terminal/activityEvents";

export type FormattedConfluaMcpSummary = {
  summaryKey: string;
  summaryParams: Record<string, string | number>;
  statusKey?: string;
  badgeKey?: string;
  badgeText?: string;
  previewText?: string;
};

export type ConfluaSummaryTranslator = (
  key: string,
  params?: Record<string, string | number>,
) => string;

export type RenderedConfluaMcpSummary = {
  summaryText: string;
  badgeText?: string;
  previewText?: string;
};

const KNOWN_TASK_STATUSES = new Set(["todo", "in_progress", "blocked", "done", "cancelled"]);

const ACTION_ALIASES: Record<string, string> = {
  message_publish: "message_publish",
  message_get: "message_get",
  message_publication_get: "message_publication_get",
  publication_get: "message_publication_get",
  member_context: "member_context",
  message_list: "message_list",
  member_catalog: "member_catalog",
  member_tree: "member_tree",
  task_create: "task_create",
  task_update: "task_update",
  task_delete: "task_delete",
  task_get: "task_get",
  task_list: "task_list",
  member_add: "member_add",
  member_update: "member_update",
  member_remove: "member_remove",
  member_interrupt: "member_interrupt",
  member_resume: "member_resume",
  member_close_session: "member_close_session",
  member_bind: "member_bind",
  member_unbind: "member_unbind",
  channel_create: "channel_create",
  channel_update: "channel_update",
  channel_archive: "channel_archive",
  channel_unarchive: "channel_unarchive",
  channel_list: "channel_list",
  channel_skills: "channel_skills",
  queue_list: "queue_list",
  queue_clear: "queue_clear",
  queue_delete: "queue_delete",
  image_upload: "image_upload",
};

const MAX_JSON_UNWRAP_DEPTH = 4;

function normalizeIdentifier(raw: string): string {
  const stripped = raw
    .trim()
    .replace(/^mcp__conflua__/, "")
    .replace(/^conflua[.:]/, "");
  return stripped
    .replace(/([a-z0-9])([A-Z])/g, "$1_$2")
    .replace(/[.\-\s]+/g, "_")
    .toLowerCase();
}

function resolveCanonicalAction(summary: ConfluaMcpSummary): string {
  const normalizedAction = normalizeIdentifier(summary.actionKey);
  if (normalizedAction && normalizedAction !== "generic" && ACTION_ALIASES[normalizedAction]) {
    return ACTION_ALIASES[normalizedAction];
  }
  const normalizedTool = normalizeIdentifier(summary.tool);
  if (normalizedTool && ACTION_ALIASES[normalizedTool]) {
    return ACTION_ALIASES[normalizedTool];
  }
  return "generic";
}

function readStringField(
  fields: Record<string, ConfluaMcpSummaryFieldValue>,
  key: string,
): string | undefined {
  const value = fields[key];
  if (typeof value !== "string") {
    return undefined;
  }
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : undefined;
}

function readNumberField(
  fields: Record<string, ConfluaMcpSummaryFieldValue>,
  key: string,
): number | undefined {
  const value = fields[key];
  if (typeof value === "number" && Number.isFinite(value)) {
    return value;
  }
  if (typeof value === "string" && /^-?\d+$/.test(value.trim())) {
    const parsed = Number(value.trim());
    return Number.isFinite(parsed) ? parsed : undefined;
  }
  return undefined;
}

function resolveTaskStatusKey(status: string | undefined): string | undefined {
  if (!status || !KNOWN_TASK_STATUSES.has(status)) {
    return undefined;
  }
  return `tasks.states.${status}`;
}

function withOptionalExtras(
  base: Pick<FormattedConfluaMcpSummary, "summaryKey" | "summaryParams">,
  extras: Partial<Omit<FormattedConfluaMcpSummary, "summaryKey" | "summaryParams">>,
): FormattedConfluaMcpSummary {
  return {
    ...base,
    ...(extras.statusKey ? { statusKey: extras.statusKey } : {}),
    ...(extras.badgeKey ? { badgeKey: extras.badgeKey } : {}),
    ...(extras.badgeText ? { badgeText: extras.badgeText } : {}),
    ...(extras.previewText ? { previewText: extras.previewText } : {}),
  };
}

export function formatConfluaMcpSummary(summary: ConfluaMcpSummary): FormattedConfluaMcpSummary {
  const fields = summary.fields;
  const action = resolveCanonicalAction(summary);

  switch (action) {
    case "message_publish": {
      const seq = readNumberField(fields, "seq");
      const recipientCount = readNumberField(fields, "recipientCount");
      const replyToSeq = readNumberField(fields, "replyToSeq");
      const previewText = readStringField(fields, "preview");
      const badgeText =
        replyToSeq !== undefined
          ? `↩ #${replyToSeq}`
          : recipientCount !== undefined
            ? `@${recipientCount}`
            : undefined;
      return withOptionalExtras(
        seq !== undefined
          ? {
              summaryKey: "terminal.confluaMcp.messagePublishWithSeq",
              summaryParams: { seq },
            }
          : {
              summaryKey: "terminal.confluaMcp.messagePublish",
              summaryParams: {},
            },
        { badgeText, previewText },
      );
    }

    case "message_get": {
      const seq = readNumberField(fields, "seq");
      const status = readStringField(fields, "status");
      return withOptionalExtras(
        seq !== undefined
          ? {
              summaryKey: "terminal.confluaMcp.messageGetWithSeq",
              summaryParams: { seq },
            }
          : {
              summaryKey: "terminal.confluaMcp.messageGet",
              summaryParams: {},
            },
        { badgeText: status },
      );
    }

    case "message_publication_get": {
      const seq = readNumberField(fields, "seq");
      const status = readStringField(fields, "status");
      return withOptionalExtras(
        seq !== undefined
          ? {
              summaryKey: "terminal.confluaMcp.messagePublicationGetWithSeq",
              summaryParams: { seq },
            }
          : {
              summaryKey: "terminal.confluaMcp.messagePublicationGet",
              summaryParams: {},
            },
        { badgeText: status },
      );
    }

    case "member_context": {
      const count = readNumberField(fields, "count");
      const keyword = readStringField(fields, "keyword");
      return withOptionalExtras(
        count !== undefined
          ? {
              summaryKey: "terminal.confluaMcp.memberContextWithCount",
              summaryParams: { count },
            }
          : {
              summaryKey: "terminal.confluaMcp.memberContext",
              summaryParams: {},
            },
        { previewText: keyword },
      );
    }

    case "message_list": {
      const count = readNumberField(fields, "count");
      const keyword = readStringField(fields, "keyword");
      return withOptionalExtras(
        count !== undefined
          ? {
              summaryKey: "terminal.confluaMcp.messageListWithCount",
              summaryParams: { count },
            }
          : {
              summaryKey: "terminal.confluaMcp.messageList",
              summaryParams: {},
            },
        { previewText: keyword },
      );
    }

    case "member_catalog": {
      const memberCount = readNumberField(fields, "memberCount");
      const channelName = readStringField(fields, "channelName");
      return withOptionalExtras(
        memberCount !== undefined
          ? {
              summaryKey: "terminal.confluaMcp.memberCatalogWithCount",
              summaryParams: { memberCount },
            }
          : {
              summaryKey: "terminal.confluaMcp.memberCatalog",
              summaryParams: {},
            },
        { badgeText: channelName },
      );
    }

    case "member_tree": {
      const memberCount = readNumberField(fields, "memberCount");
      const channelName = readStringField(fields, "channelName");
      return withOptionalExtras(
        memberCount !== undefined
          ? {
              summaryKey: "terminal.confluaMcp.memberTreeWithCount",
              summaryParams: { memberCount },
            }
          : {
              summaryKey: "terminal.confluaMcp.memberTree",
              summaryParams: {},
            },
        { badgeText: channelName },
      );
    }

    case "task_create": {
      const taskSeq = readNumberField(fields, "taskSeq");
      const title = readStringField(fields, "title");
      const status = readStringField(fields, "status");
      const statusKey = resolveTaskStatusKey(status);
      return withOptionalExtras(
        taskSeq !== undefined
          ? {
              summaryKey: "terminal.confluaMcp.taskCreateWithSeq",
              summaryParams: { taskSeq },
            }
          : {
              summaryKey: "terminal.confluaMcp.taskCreate",
              summaryParams: {},
            },
        { statusKey, badgeKey: statusKey, badgeText: status, previewText: title },
      );
    }

    case "task_update": {
      const taskSeq = readNumberField(fields, "taskSeq");
      const title = readStringField(fields, "title");
      const status = readStringField(fields, "status");
      const statusKey = resolveTaskStatusKey(status);
      if (taskSeq !== undefined && status !== undefined) {
        return withOptionalExtras(
          {
            summaryKey: "terminal.confluaMcp.taskUpdateWithStatus",
            summaryParams: { taskSeq, status },
          },
          { statusKey, previewText: title },
        );
      }
      return withOptionalExtras(
        taskSeq !== undefined
          ? {
              summaryKey: "terminal.confluaMcp.taskUpdateWithSeq",
              summaryParams: { taskSeq },
            }
          : {
              summaryKey: "terminal.confluaMcp.taskUpdate",
              summaryParams: {},
            },
        { statusKey, badgeKey: statusKey, badgeText: status, previewText: title },
      );
    }

    case "task_delete": {
      const taskSeq = readNumberField(fields, "taskSeq");
      const title = readStringField(fields, "title");
      return withOptionalExtras(
        taskSeq !== undefined
          ? {
              summaryKey: "terminal.confluaMcp.taskDeleteWithSeq",
              summaryParams: { taskSeq },
            }
          : {
              summaryKey: "terminal.confluaMcp.taskDelete",
              summaryParams: {},
            },
        { previewText: title },
      );
    }

    case "task_get": {
      const taskSeq = readNumberField(fields, "taskSeq");
      const title = readStringField(fields, "title");
      const status = readStringField(fields, "status");
      const statusKey = resolveTaskStatusKey(status);
      return withOptionalExtras(
        taskSeq !== undefined
          ? {
              summaryKey: "terminal.confluaMcp.taskGetWithSeq",
              summaryParams: { taskSeq },
            }
          : {
              summaryKey: "terminal.confluaMcp.taskGet",
              summaryParams: {},
            },
        { statusKey, badgeKey: statusKey, badgeText: status, previewText: title },
      );
    }

    case "task_list": {
      const count = readNumberField(fields, "count");
      return count !== undefined
        ? {
            summaryKey: "terminal.confluaMcp.taskListWithCount",
            summaryParams: { count },
          }
        : {
            summaryKey: "terminal.confluaMcp.taskList",
            summaryParams: {},
          };
    }

    case "member_add":
    case "member_update":
    case "member_remove":
    case "member_interrupt":
    case "member_resume":
    case "member_close_session":
    case "member_bind":
    case "member_unbind": {
      const memberName = readStringField(fields, "memberName");
      const runtime = readStringField(fields, "runtime");
      const keyPrefix = memberActionKeyPrefix(action);
      return withOptionalExtras(
        memberName !== undefined
          ? {
              summaryKey: `terminal.confluaMcp.${keyPrefix}WithName`,
              summaryParams: { memberName },
            }
          : {
              summaryKey: `terminal.confluaMcp.${keyPrefix}`,
              summaryParams: {},
            },
        { badgeText: runtime },
      );
    }

    case "channel_create":
    case "channel_update":
    case "channel_archive":
    case "channel_unarchive": {
      const channelName = readStringField(fields, "channelName");
      const keyPrefix = channelActionKeyPrefix(action);
      return channelName !== undefined
        ? {
            summaryKey: `terminal.confluaMcp.${keyPrefix}WithName`,
            summaryParams: { channelName },
          }
        : {
            summaryKey: `terminal.confluaMcp.${keyPrefix}`,
            summaryParams: {},
          };
    }

    case "channel_list": {
      const count = readNumberField(fields, "count");
      return count !== undefined
        ? {
            summaryKey: "terminal.confluaMcp.channelListWithCount",
            summaryParams: { count },
          }
        : {
            summaryKey: "terminal.confluaMcp.channelList",
            summaryParams: {},
          };
    }

    case "channel_skills": {
      const count = readNumberField(fields, "count");
      const channelName = readStringField(fields, "channelName");
      return withOptionalExtras(
        count !== undefined
          ? {
              summaryKey: "terminal.confluaMcp.channelSkillsWithCount",
              summaryParams: { count },
            }
          : {
              summaryKey: "terminal.confluaMcp.channelSkills",
              summaryParams: {},
            },
        { badgeText: channelName },
      );
    }

    case "queue_list": {
      const count = readNumberField(fields, "count");
      return count !== undefined
        ? {
            summaryKey: "terminal.confluaMcp.queueListWithCount",
            summaryParams: { count },
          }
        : {
            summaryKey: "terminal.confluaMcp.queueList",
            summaryParams: {},
          };
    }

    case "queue_clear": {
      const count = readNumberField(fields, "count");
      return count !== undefined
        ? {
            summaryKey: "terminal.confluaMcp.queueClearWithCount",
            summaryParams: { count },
          }
        : {
            summaryKey: "terminal.confluaMcp.queueClear",
            summaryParams: {},
          };
    }

    case "queue_delete": {
      const count = readNumberField(fields, "count");
      return count !== undefined
        ? {
            summaryKey: "terminal.confluaMcp.queueDeleteWithCount",
            summaryParams: { count },
          }
        : {
            summaryKey: "terminal.confluaMcp.queueDelete",
            summaryParams: {},
          };
    }

    case "image_upload": {
      const filename = readStringField(fields, "filename");
      return filename !== undefined
        ? {
            summaryKey: "terminal.confluaMcp.imageUploadWithFilename",
            summaryParams: { filename },
          }
        : {
            summaryKey: "terminal.confluaMcp.imageUpload",
            summaryParams: {},
          };
    }

    default: {
      const errorMessage = readStringField(fields, "errorMessage");
      return withOptionalExtras(
        {
          summaryKey: "terminal.confluaMcp.generic",
          summaryParams: { tool: summary.tool },
        },
        { previewText: errorMessage },
      );
    }
  }
}

function memberActionKeyPrefix(
  action:
    | "member_add"
    | "member_update"
    | "member_remove"
    | "member_interrupt"
    | "member_resume"
    | "member_close_session"
    | "member_bind"
    | "member_unbind",
): string {
  switch (action) {
    case "member_add":
      return "memberAdd";
    case "member_update":
      return "memberUpdate";
    case "member_remove":
      return "memberRemove";
    case "member_interrupt":
      return "memberInterrupt";
    case "member_resume":
      return "memberResume";
    case "member_close_session":
      return "memberCloseSession";
    case "member_bind":
      return "memberBind";
    case "member_unbind":
      return "memberUnbind";
  }
}

function channelActionKeyPrefix(
  action: "channel_create" | "channel_update" | "channel_archive" | "channel_unarchive",
): string {
  switch (action) {
    case "channel_create":
      return "channelCreate";
    case "channel_update":
      return "channelUpdate";
    case "channel_archive":
      return "channelArchive";
    case "channel_unarchive":
      return "channelUnarchive";
  }
}

export function renderConfluaMcpSummary(
  summary: ConfluaMcpSummary,
  t: ConfluaSummaryTranslator,
): RenderedConfluaMcpSummary {
  const formatted = formatConfluaMcpSummary(summary);
  const localizedParams = formatted.statusKey
    ? { ...formatted.summaryParams, status: t(formatted.statusKey) }
    : formatted.summaryParams;
  const summaryText = t(formatted.summaryKey, localizedParams);
  const badgeText = formatted.badgeKey ? t(formatted.badgeKey) : formatted.badgeText;
  return {
    summaryText,
    ...(badgeText ? { badgeText } : {}),
    ...(formatted.previewText ? { previewText: formatted.previewText } : {}),
  };
}

function tryParseStructuredJson(raw: string): unknown {
  const trimmed = raw.trim();
  if (!(
    (trimmed.startsWith("{") && trimmed.endsWith("}")) ||
    (trimmed.startsWith("[") && trimmed.endsWith("]"))
  )) {
    return undefined;
  }
  try {
    const parsed: unknown = JSON.parse(trimmed);
    return parsed && typeof parsed === "object" ? parsed : undefined;
  } catch {
    return undefined;
  }
}

function unwrapNestedJson(value: unknown, depth: number, seen: Set<object>): unknown {
  if (depth >= MAX_JSON_UNWRAP_DEPTH) {
    return value;
  }
  if (typeof value === "string") {
    const parsed = tryParseStructuredJson(value);
    if (parsed !== undefined) {
      return unwrapNestedJson(parsed, depth + 1, seen);
    }
    return value;
  }
  if (!value || typeof value !== "object") {
    return value;
  }
  if (seen.has(value)) {
    return value;
  }
  seen.add(value);
  if (Array.isArray(value)) {
    const result = value.map((item) => unwrapNestedJson(item, depth + 1, seen));
    seen.delete(value);
    return result;
  }
  const output: Record<string, unknown> = {};
  for (const [key, entry] of Object.entries(value as Record<string, unknown>)) {
    output[key] = unwrapNestedJson(entry, depth + 1, seen);
  }
  seen.delete(value);
  return output;
}

export function formatJsonDetail(value: unknown): string {
  if (value === null || value === undefined) {
    return "";
  }
  if (typeof value === "string") {
    const parsed = tryParseStructuredJson(value);
    if (parsed === undefined) {
      return value;
    }
    try {
      return JSON.stringify(unwrapNestedJson(parsed, 1, new Set()), null, 2);
    } catch {
      return value;
    }
  }
  if (typeof value !== "object") {
    return String(value);
  }
  try {
    return JSON.stringify(unwrapNestedJson(value, 0, new Set()), null, 2);
  } catch {
    return String(value);
  }
}
