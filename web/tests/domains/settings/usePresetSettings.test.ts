import { beforeEach, expect, it, vi } from "vitest";

import { usePresetSettings } from "@/domains/settings/usePresetSettings";
import { ApiClientError } from "@/services/api";
import {
  createMemberRole,
  deleteMemberRole,
  listMemberRoles,
  updateMemberRole,
} from "@/services/memberRoleApi";
import {
  createTopicTemplate,
  deleteTopicTemplate,
  listTopicTemplates,
  updateTopicTemplate,
} from "@/services/topicTemplateApi";

vi.mock("@/services/memberRoleApi");
vi.mock("@/services/topicTemplateApi");

const reviewer = { id: "reviewer", name: "Reviewer", prompt: "Read\nReview" };

function rolePreset({ id, name, prompt }: typeof reviewer) {
  return { id, name, detail: prompt };
}

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(listMemberRoles).mockResolvedValue([reviewer]);
});

it("validates fields and saves the normalized draft using the server response", async () => {
  const model = usePresetSettings("roles");
  await model.load();
  model.openEditor();
  await model.save();
  expect(model.fieldErrors.value).toMatchObject({
    name: { key: "memberRoles.invalidName" },
    detail: { key: "memberRoles.invalidDetail" },
  });
  expect(createMemberRole).not.toHaveBeenCalled();

  model.name.value = "  Developer ";
  model.detail.value = "  Plan\nBuild  ";
  const created = { id: "developer", name: "Developer", prompt: "Plan\nBuild" };
  vi.mocked(createMemberRole).mockResolvedValue(created);
  await model.save();
  expect(createMemberRole).toHaveBeenCalledWith({ name: "Developer", prompt: "Plan\nBuild" });
  expect(model.presets.value).toEqual([rolePreset(reviewer), rolePreset(created)]);
  expect(model.dialog.value).toBeUndefined();
});

it("keeps the API order and updates a renamed role in place", async () => {
  const architect = { id: "architect", name: "Architect", prompt: "Plan" };
  vi.mocked(listMemberRoles).mockResolvedValue([reviewer, architect]);
  const model = usePresetSettings("roles");
  await model.load();
  expect(model.presets.value).toEqual([rolePreset(reviewer), rolePreset(architect)]);

  model.openEditor(rolePreset(reviewer));
  model.name.value = "Verifier";
  const renamed = { ...reviewer, name: "Verifier" };
  vi.mocked(updateMemberRole).mockResolvedValue(renamed);
  await model.save();
  expect(model.presets.value).toEqual([rolePreset(renamed), rolePreset(architect)]);
});

it("keeps the edit draft on a name conflict and keeps the row if deletion fails", async () => {
  const model = usePresetSettings("roles");
  await model.load();
  model.openEditor(rolePreset(reviewer));
  expect(model.detail.value).toBe("Read\nReview");
  model.name.value = "Developer";
  vi.mocked(updateMemberRole).mockRejectedValue(
    new ApiClientError("Duplicate", "http_error", { code: "member_role_name_conflict" }),
  );
  await model.save();
  expect(model.fieldErrors.value.name?.key).toBe("errors.member_role_name_conflict");
  expect(model.name.value).toBe("Developer");
  expect(model.dialog.value?.kind).toBe("edit");
  expect(model.presets.value).toEqual([rolePreset(reviewer)]);
  model.close();

  model.openDelete(rolePreset(reviewer));
  vi.mocked(deleteMemberRole).mockRejectedValueOnce(new Error("Network error"));
  await model.remove();
  expect(model.actionError.value?.key).toBe("errors.remove");
  expect(model.presets.value).toEqual([rolePreset(reviewer)]);
  expect(model.dialog.value?.kind).toBe("delete");
  await model.remove();
  expect(model.presets.value).toEqual([]);
  expect(model.dialog.value).toBeUndefined();
});

it("manages topic templates with an optional description independently of roles", async () => {
  const created = { id: "triage", name: "Triage", description: "" };
  vi.mocked(listTopicTemplates).mockResolvedValue([]);
  vi.mocked(createTopicTemplate).mockResolvedValue(created);
  vi.mocked(updateTopicTemplate).mockResolvedValue({ ...created, description: "Inbox" });
  vi.mocked(deleteTopicTemplate).mockResolvedValue(undefined);
  const model = usePresetSettings("topics");
  await model.load();
  expect(model.presets.value).toEqual([]);

  model.openEditor();
  model.name.value = "  Triage  ";
  await model.save();
  expect(createTopicTemplate).toHaveBeenCalledWith({ name: "Triage", description: "" });
  const preset = { id: "triage", name: "Triage", detail: "" };
  expect(model.presets.value).toEqual([preset]);

  model.openEditor(preset);
  model.detail.value = " Inbox ";
  await model.save();
  expect(updateTopicTemplate).toHaveBeenCalledWith("triage", {
    name: "Triage",
    description: "Inbox",
  });
  const edited = { ...preset, detail: "Inbox" };
  expect(model.presets.value).toEqual([edited]);

  model.openDelete(edited);
  await model.remove();
  expect(deleteTopicTemplate).toHaveBeenCalledWith("triage");
  expect(model.presets.value).toEqual([]);
  expect(listMemberRoles).not.toHaveBeenCalled();
});
