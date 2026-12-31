<template>
  <TabsContent value="existing" class="setup-field">
    <AppLoading v-if="sessionsLoading" class="session-state">{{
      t("setup.loadingSessions")
    }}</AppLoading>
    <p v-else-if="sessionsError" class="field-error" role="alert">
      {{ translateMessage(sessionsError) }}
    </p>
    <template v-else>
      <AppInput
        v-if="showSessionFilter"
        id="setup-session-filter"
        :model-value="sessionQuery"
        :maxlength="120"
        :disabled="saving"
        :placeholder="t('setup.filterSessionsPlaceholder')"
        :aria-label="t('setup.filterSessions')"
        :clear-label="t('setup.clearSessionFilter')"
        autocomplete="off"
        @update:model-value="$emit('update:sessionQuery', $event)"
        @keydown.enter.prevent
      />
      <RadioGroupRoot
        :model-value="sessionId"
        class="session-candidate-list"
        :disabled="saving"
        :aria-label="t('setup.existingSession')"
        :aria-invalid="sessionSelectionUnavailable || !!sessionError"
        :aria-describedby="
          sessionSelectionUnavailable || sessionError ? 'setup-session-error' : undefined
        "
        @update:model-value="$emit('update:sessionId', String($event))"
      >
        <AppTooltip
          v-for="session in filteredAvailableSessions.slice(0, availableLimit)"
          :key="session.id"
          :text="`${session.name} · ${t('setup.joinedChannels')} ${joinedChannels(session)}`"
        >
          <template #content>
            <div class="session-candidate-tooltip">
              <div class="session-candidate-tooltip-title">{{ session.name }}</div>
              <div class="session-candidate-tooltip-meta">
                {{ t("setup.joinedChannels") }} {{ joinedChannels(session) }}
              </div>
            </div>
          </template>
          <RadioGroupItem :value="session.id" class="session-candidate session-candidate-choice">
            <span class="session-candidate-heading">
              <span class="session-candidate-name">{{ session.name }}</span>
              <span class="session-candidate-meta session-candidate-state">{{
                sessionStatus(session)
              }}</span>
            </span>
          </RadioGroupItem>
        </AppTooltip>
        <div
          v-if="filteredAvailableSessions.length > availableLimit"
          class="session-candidate session-candidate-load-more-row"
        >
          <button
            type="button"
            class="session-candidate-load-more"
            :disabled="saving"
            @click="availableLimit += SESSION_LIST_PAGE_SIZE"
          >
            {{ t("setup.loadMoreSessions") }}
          </button>
        </div>
        <p
          v-if="!filteredAvailableSessions.length"
          class="session-candidate session-candidate-meta"
        >
          {{
            t(
              activeSessionQuery.trim() && availableSessions.length
                ? "setup.noMatchingSessions"
                : hasAnySessions
                  ? "setup.noAvailable"
                  : "setup.noSessions",
            )
          }}
        </p>
      </RadioGroupRoot>
    </template>
    <p
      v-if="sessionSelectionUnavailable || sessionError"
      id="setup-session-error"
      class="field-error"
    >
      {{ t(sessionSelectionUnavailable ? "validation.sessionUnavailable" : "validation.session") }}
    </p>
    <div v-if="!sessionsLoading && !sessionsError" class="setup-external-option">
      <AppCheckbox
        :model-value="Boolean(externalSession)"
        :disabled="saving"
        class="setup-external-checkbox"
        @update:model-value="$emit('update:externalSession', Boolean($event))"
      >
        <span>{{ t("setup.externalSessionLabel") }}</span>
      </AppCheckbox>
      <p class="field-hint">{{ t("setup.externalSessionHint") }}</p>
    </div>
    <CollapsibleRoot
      v-if="!sessionsLoading && !sessionsError && filteredUnavailableSessions.length"
      :open="unavailableOpen"
      :disabled="saving"
      @update:open="$emit('update:unavailableOpen', $event)"
    >
      <CollapsibleTrigger class="session-candidate-toggle">
        <AppIcon name="chevron" />{{ t("setup.unavailableSessions") }}
      </CollapsibleTrigger>
      <CollapsibleContent>
        <ul class="session-candidate-list" :aria-label="t('setup.unavailableSessions')">
          <li
            v-for="session in filteredUnavailableSessions.slice(0, unavailableLimit)"
            :key="session.id"
            class="session-candidate"
          >
            <span class="session-candidate-heading">
              <span class="session-candidate-name" :title="session.name">{{ session.name }}</span>
              <AppTooltip :text="unavailableReason(session)">
                <button type="button" class="session-candidate-status">
                  {{ sessionStatus(session) }}
                </button>
              </AppTooltip>
            </span>
          </li>
          <li
            v-if="filteredUnavailableSessions.length > unavailableLimit"
            class="session-candidate session-candidate-load-more-row"
          >
            <button
              type="button"
              class="session-candidate-load-more"
              :disabled="saving"
              @click="unavailableLimit += SESSION_LIST_PAGE_SIZE"
            >
              {{ t("setup.loadMoreSessions") }}
            </button>
          </li>
        </ul>
      </CollapsibleContent>
    </CollapsibleRoot>
  </TabsContent>
</template>

<script setup lang="ts">
  import {
    CollapsibleContent,
    CollapsibleRoot,
    CollapsibleTrigger,
    RadioGroupItem,
    RadioGroupRoot,
    TabsContent,
  } from "reka-ui";
  import { ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppCheckbox from "@/components/AppCheckbox.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import {
    existingSessionStatusKey,
    existingSessionUnavailableReasonKey,
  } from "@/domains/room/sessionCandidates";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import type { AgentRuntime, SessionCandidate } from "@/services/roomApi";

  const SESSION_LIST_PAGE_SIZE = 5;

  const props = defineProps<{
    saving: boolean;
    runtime: AgentRuntime;
    sessionsLoading?: boolean;
    sessionsError?: MessageDescriptor | null;
    hasAnySessions: boolean;
    availableSessions: SessionCandidate[];
    filteredAvailableSessions: SessionCandidate[];
    filteredUnavailableSessions: SessionCandidate[];
    showSessionFilter: boolean;
    activeSessionQuery: string;
    sessionQuery: string;
    sessionId: string;
    sessionSelectionUnavailable: boolean;
    sessionError?: MessageDescriptor;
    unavailableOpen: boolean;
    externalSession?: boolean;
  }>();

  defineEmits<{
    "update:sessionQuery": [value: string];
    "update:sessionId": [value: string];
    "update:unavailableOpen": [value: boolean];
    "update:externalSession": [value: boolean];
  }>();

  const { t, te } = useI18n();
  const availableLimit = ref(SESSION_LIST_PAGE_SIZE);
  const unavailableLimit = ref(SESSION_LIST_PAGE_SIZE);

  function resetLimits(): void {
    availableLimit.value = SESSION_LIST_PAGE_SIZE;
    unavailableLimit.value = SESSION_LIST_PAGE_SIZE;
  }

  watch(() => [props.activeSessionQuery, props.runtime, props.sessionsLoading], resetLimits);

  function sessionStatus(session: SessionCandidate): string {
    return t(existingSessionStatusKey(session, props.runtime));
  }

  function unavailableReason(session: SessionCandidate): string {
    return t(existingSessionUnavailableReasonKey(session, props.runtime, te));
  }

  function joinedChannels(session: SessionCandidate): string {
    return (
      session.joinedChannels
        .map((channel) => (channel.isDefault ? t("channel.default") : channel.name))
        .join(", ") || t("setup.noJoinedChannels")
    );
  }
</script>
