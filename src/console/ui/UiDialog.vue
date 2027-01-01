<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, useId, watch } from "vue";

const props = defineProps<{ title: string; busy?: boolean }>();
const emit = defineEmits<{ close: [] }>();

const dialogRef = ref<HTMLElement | null>(null);
const titleId = useId();
let previousFocus: HTMLElement | null = null;

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function focusables(): HTMLElement[] {
  if (!dialogRef.value) return [];
  return Array.from(dialogRef.value.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    (item) => item.offsetParent !== null,
  );
}

function focusInitial(): void {
  const items = focusables();
  (items[0] ?? dialogRef.value)?.focus();
}

function requestClose(): void {
  if (!props.busy) emit("close");
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === "Escape") {
    if (!props.busy) {
      event.preventDefault();
      emit("close");
    }
    return;
  }
  if (event.key !== "Tab") return;
  const items = focusables();
  if (items.length === 0) {
    event.preventDefault();
    dialogRef.value?.focus();
    return;
  }
  const first = items[0];
  const last = items[items.length - 1];
  const active = document.activeElement;
  if (event.shiftKey && (active === first || active === dialogRef.value)) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && active === last) {
    event.preventDefault();
    first.focus();
  }
}

onMounted(async () => {
  previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  document.addEventListener("keydown", onKeydown, true);
  await nextTick();
  focusInitial();
});

onBeforeUnmount(() => {
  document.removeEventListener("keydown", onKeydown, true);
  previousFocus?.focus();
});

watch(
  () => props.busy,
  async (busy) => {
    if (busy) {
      dialogRef.value?.focus();
      return;
    }
    await nextTick();
    if (!dialogRef.value?.contains(document.activeElement)) focusInitial();
  },
);
</script>

<template>
  <Teleport to="body">
    <div class="dialog-backdrop" @mousedown.self="requestClose">
      <div
        ref="dialogRef"
        class="dialog"
        role="dialog"
        aria-modal="true"
        :aria-labelledby="titleId"
        tabindex="-1"
      >
        <h2 :id="titleId" class="dialog-title">{{ title }}</h2>
        <div class="dialog-body"><slot /></div>
        <div class="dialog-footer"><slot name="footer" /></div>
      </div>
    </div>
  </Teleport>
</template>
