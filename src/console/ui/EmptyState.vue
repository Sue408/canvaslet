<script setup lang="ts">
import AppIcon from "./AppIcon.vue";

defineProps<{ icon?: string; title: string; hint?: string }>();
</script>

<template>
  <div class="empty-state">
    <AppIcon v-if="icon" :name="icon" class="empty-icon" />
    <p class="empty-title">{{ title }}</p>
    <p v-if="hint" class="empty-hint">{{ hint }}</p>
  </div>
</template>
