import { apiClient } from "@/services/api";

export type TopicTemplate = { id: string; name: string; description: string; isActive: boolean };
export type TopicTemplateInput = Pick<TopicTemplate, "name" | "description" | "isActive">;

const templatesPath = "/api/topic-template";

function templatePath(templateId: string): string {
  return `${templatesPath}/${encodeURIComponent(templateId)}`;
}

export async function listTopicTemplates(): Promise<TopicTemplate[]> {
  const { data } = await apiClient.get<TopicTemplate[]>(templatesPath);
  return data;
}

export async function createTopicTemplate(request: TopicTemplateInput): Promise<TopicTemplate> {
  const { data } = await apiClient.post<TopicTemplate>(templatesPath, request);
  return data;
}

export async function updateTopicTemplate(
  templateId: string,
  request: TopicTemplateInput,
): Promise<TopicTemplate> {
  const { data } = await apiClient.patch<TopicTemplate>(templatePath(templateId), request);
  return data;
}

export async function deleteTopicTemplate(templateId: string): Promise<void> {
  await apiClient.delete(templatePath(templateId));
}

export async function setTopicTemplateActivation(
  templateId: string,
  isActive: boolean,
): Promise<TopicTemplate> {
  const { data } = await apiClient.put<TopicTemplate>(`${templatePath(templateId)}/activation`, {
    isActive,
  });
  return data;
}
