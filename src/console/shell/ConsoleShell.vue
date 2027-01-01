<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted } from "vue";
import type { DragDropEvent, Unlisten } from "../api/contract";
import ConfirmDialog from "../dialogs/ConfirmDialog.vue";
import ScreenPickerDialog from "../dialogs/ScreenPickerDialog.vue";
import SetPickerDialog from "../dialogs/SetPickerDialog.vue";
import { t } from "../i18n";
import { errorText, normalizeError } from "../lib/errors";
import { importSets, subscribeDragDrop } from "../store/engine";
import { toast, toastError, ui, type DialogState } from "../store/ui";
import StatusBanner from "../ui/StatusBanner.vue";
import ToastHost from "../ui/ToastHost.vue";
import ComponentsView from "../views/ComponentsView.vue";
import DesktopView from "../views/DesktopView.vue";
import LogsView from "../views/LogsView.vue";
import PerformanceView from "../views/PerformanceView.vue";
import SettingsView from "../views/SettingsView.vue";
import DragOverlay from "./DragOverlay.vue";
import EngineToggle from "./EngineToggle.vue";
import SideNav from "./SideNav.vue";
import TitleBar from "./TitleBar.vue";

type ConfirmState = Extract<
  DialogState,
  { kind: "confirm-unmount" | "confirm-remove-binding" | "confirm-delete-set" }
>;

let unlisten: Unlisten | null = null;

onMounted(async () => {
  try {
    unlisten = await subscribeDragDrop(onDragDrop);
  } catch (error) {
    toastError(error);
  }
});

onBeforeUnmount(() => {
  unlisten?.();
});

async function importPaths(paths: string[]): Promise<void> {
  if (paths.length === 0) return;
  try {
    const result = await importSets(paths);
    if (result.imported.length > 0) {
      toast("success", t("toast.imported", { n: result.imported.length }));
    }
    for (const failure of result.failed) {
      const normalized = normalizeError(failure);
      toast(
        "error",
        t("toast.importFailed", {
          path: failure.path,
          message: errorText(normalized, t),
        }),
      );
    }
  } catch (error) {
    toastError(error);
  }
}

function onDragDrop(event: DragDropEvent): void {
  if (event.type === "enter" || event.type === "over") {
    ui.dragging = true;
    return;
  }
  ui.dragging = false;
  if (event.type === "drop") void importPaths(event.paths);
}

const confirmDialog = computed<ConfirmState | null>(() => {
  const dialog = ui.dialog;
  if (
    dialog &&
    (dialog.kind === "confirm-unmount" ||
      dialog.kind === "confirm-remove-binding" ||
      dialog.kind === "confirm-delete-set")
  ) {
    return dialog;
  }
  return null;
});
</script>

<template>
  <div class="app" :class="{ 'is-dragging': ui.dragging }">
    <svg width="0" height="0" class="icon-sprite" aria-hidden="true">
      <symbol id="i-monitor" viewBox="0 0 24 24">
        <rect x="3" y="4" width="18" height="12" rx="2" />
        <path d="M8 20h8M12 16v4" />
      </symbol>
      <symbol id="i-activity" viewBox="0 0 24 24">
        <path d="M3 12h4l2.5-7 5 14L17 12h4" />
      </symbol>
      <symbol id="i-layers" viewBox="0 0 24 24">
        <path d="m12 3 9 5-9 5-9-5z" />
        <path d="m3 13 9 5 9-5" />
      </symbol>
      <symbol id="i-list" viewBox="0 0 24 24">
        <path d="M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01" />
      </symbol>
      <symbol id="i-settings" viewBox="0 0 24 24">
        <path d="M4 6h10M18 6h2M4 12h2M10 12h10M4 18h7M15 18h5" />
        <circle cx="16" cy="6" r="2" />
        <circle cx="8" cy="12" r="2" />
        <circle cx="13" cy="18" r="2" />
      </symbol>
      <symbol id="i-search" viewBox="0 0 24 24">
        <circle cx="11" cy="11" r="6.5" />
        <path d="m16 16 4.5 4.5" />
      </symbol>
      <symbol id="i-refresh" viewBox="0 0 24 24">
        <path d="M20 11a8 8 0 0 0-14.9-3M4 4v4h4M4 13a8 8 0 0 0 14.9 3M20 20v-4h-4" />
      </symbol>
      <symbol id="i-file" viewBox="0 0 24 24">
        <path d="M6 3h8l4 4v14H6z" />
        <path d="M14 3v4h4" />
      </symbol>
      <symbol id="i-folder" viewBox="0 0 24 24">
        <path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
      </symbol>
      <symbol id="i-external" viewBox="0 0 24 24">
        <path d="M14 4h6v6M20 4l-9 9" />
        <path d="M18 13v6H5V6h6" />
      </symbol>
      <symbol id="i-trash" viewBox="0 0 24 24">
        <path d="M4 7h16M9 7V4h6v3M7 7l1 13h8l1-13M10 11v5M14 11v5" />
      </symbol>
      <symbol id="i-copy" viewBox="0 0 24 24">
        <rect x="9" y="9" width="11" height="11" rx="2" />
        <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
      </symbol>
      <symbol id="i-stop" viewBox="0 0 24 24">
        <rect x="6" y="6" width="12" height="12" rx="1.5" />
      </symbol>
      <symbol id="i-play" viewBox="0 0 24 24">
        <path d="M7 4.5 19 12 7 19.5z" />
      </symbol>
      <symbol id="i-upload" viewBox="0 0 24 24">
        <path d="M12 16V4M7 9l5-5 5 5M4 16v3a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-3" />
      </symbol>
      <symbol id="i-close" viewBox="0 0 24 24">
        <path d="m6 6 12 12M18 6 6 18" />
      </symbol>
    </svg>

    <TitleBar />
    <div class="app-body">
      <SideNav>
        <template #foot>
          <EngineToggle />
        </template>
      </SideNav>
      <main class="main">
        <StatusBanner />
        <DesktopView v-if="ui.page === 'desktop'" />
        <PerformanceView v-else-if="ui.page === 'performance'" />
        <ComponentsView v-else-if="ui.page === 'components'" />
        <LogsView v-else-if="ui.page === 'logs'" />
        <SettingsView v-else />
      </main>
    </div>

    <DragOverlay />
    <ToastHost />

    <SetPickerDialog
      v-if="ui.dialog && ui.dialog.kind === 'set-picker'"
      :monitor="ui.dialog.monitor"
    />
    <ScreenPickerDialog
      v-else-if="ui.dialog && ui.dialog.kind === 'screen-picker'"
      :binding="ui.dialog.binding"
    />
    <ConfirmDialog v-else-if="confirmDialog" :dialog="confirmDialog" />
  </div>
</template>
