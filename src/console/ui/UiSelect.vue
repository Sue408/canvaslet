<script setup lang="ts">
export interface SelectOption {
  value: string;
  label: string;
}

defineProps<{ modelValue: string; options: SelectOption[] }>();
const emit = defineEmits<{ "update:modelValue": [value: string] }>();

function onChange(event: Event): void {
  emit("update:modelValue", (event.target as HTMLSelectElement).value);
}
</script>

<template>
  <select class="select" :value="modelValue" @change="onChange">
    <option v-for="option in options" :key="option.value" :value="option.value">
      {{ option.label }}
    </option>
  </select>
</template>
