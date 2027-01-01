<script setup lang="ts">
import { computed } from "vue";

const props = withDefaults(
  defineProps<{
    variant?: "secondary" | "ghost" | "danger";
    size?: "md" | "sm";
    iconOnly?: boolean;
    danger?: boolean;
  }>(),
  { variant: "secondary", size: "md", iconOnly: false, danger: false },
);

const classes = computed(() => [
  "btn",
  props.variant === "secondary"
    ? "btn-secondary"
    : props.variant === "ghost"
      ? "btn-ghost"
      : "btn-danger-ghost",
  props.size === "sm" ? "btn-sm" : "",
  props.iconOnly ? "btn-icon" : "",
  props.variant === "ghost" && props.danger ? "is-danger" : "",
]);
</script>

<template>
  <button type="button" :class="classes">
    <slot />
  </button>
</template>
