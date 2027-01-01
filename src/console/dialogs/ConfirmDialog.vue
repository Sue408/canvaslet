<script setup lang="ts">
import { computed, ref } from "vue";
import { t, type MessageKey } from "../i18n";
import { deleteSet, removeBinding } from "../store/engine";
import { closeDialog, toastError, type DialogState } from "../store/ui";
import UiButton from "../ui/UiButton.vue";
import UiDialog from "../ui/UiDialog.vue";

type ConfirmState = Extract<
  DialogState,
  { kind: "confirm-unmount" | "confirm-remove-binding" | "confirm-delete-set" }
>;

const props = defineProps<{ dialog: ConfirmState }>();
const busy = ref(false);

const title = computed(() => {
  if (props.dialog.kind === "confirm-unmount") return t("confirm.unmount.title");
  if (props.dialog.kind === "confirm-remove-binding") return t("confirm.removeBinding.title");
  return t("confirm.deleteSet.title");
});

const message = computed(() => {
  const dialog = props.dialog;
  if (dialog.kind === "confirm-unmount") {
    return dialog.monitor.affectedScreens > 1
      ? t("confirm.unmount.shared", { n: dialog.monitor.affectedScreens })
      : t("confirm.unmount.single");
  }
  if (dialog.kind === "confirm-remove-binding") {
    return t("confirm.removeBinding.message", { target: dialog.binding.target });
  }
  const key: MessageKey =
    dialog.set.state === "in_use"
      ? "confirm.deleteSet.inUse"
      : dialog.set.state === "pending"
        ? "confirm.deleteSet.pending"
        : "confirm.deleteSet.unused";
  return t(key);
});

const confirmLabel = computed(() => {
  if (props.dialog.kind === "confirm-unmount") return t("action.unmount");
  if (props.dialog.kind === "confirm-remove-binding") return t("action.remove");
  return t("action.delete");
});

async function confirm(): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  try {
    const dialog = props.dialog;
    if (dialog.kind === "confirm-unmount") {
      if (dialog.monitor.bindingIndex !== null) {
        await removeBinding(dialog.monitor.bindingIndex);
      }
    } else if (dialog.kind === "confirm-remove-binding") {
      await removeBinding(dialog.binding.index);
    } else {
      await deleteSet(dialog.set.name);
    }
    closeDialog();
  } catch (error) {
    toastError(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <UiDialog :title="title" :busy="busy" @close="closeDialog">
    <p class="dialog-message">{{ message }}</p>

    <template #footer>
      <UiButton variant="ghost" :disabled="busy" @click="closeDialog">
        {{ t("action.cancel") }}
      </UiButton>
      <UiButton variant="danger" :disabled="busy" @click="confirm">{{ confirmLabel }}</UiButton>
    </template>
  </UiDialog>
</template>
