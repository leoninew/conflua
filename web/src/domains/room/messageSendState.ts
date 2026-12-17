import type { MessageDescriptor } from "@/i18n";
import type { MessageDraft } from "@/services/roomApi";

export interface FailedSendState {
  scope: string;
  draft: MessageDraft;
  snapshot: string;
  error: MessageDescriptor;
}
