<script setup lang="ts">
import AppIcon from "./AppIcon.vue";

defineProps<{ modelValue: string; placeholder: string; label: string }>();
const emit = defineEmits<{ "update:modelValue": [value: string] }>();

function onInput(event: Event): void {
  emit("update:modelValue", (event.target as HTMLInputElement).value);
}
</script>

<template>
  <label class="search">
    <AppIcon name="search" />
    <span class="sr-only">{{ label }}</span>
    <input
      type="search"
      :value="modelValue"
      :placeholder="placeholder"
      @input="onInput"
    />
  </label>
</template>
