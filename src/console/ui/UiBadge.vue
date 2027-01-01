<script setup lang="ts">
withDefaults(defineProps<{ tone?: "accent" | "neutral" | "warning" }>(), { tone: "neutral" });
</script>

<template>
  <span class="badge" :class="`badge-${tone}`"><slot /></span>
</template>
