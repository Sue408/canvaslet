<script setup lang="ts">
import { t } from "../i18n";
import AppIcon from "../ui/AppIcon.vue";
</script>

<template>
  <div class="drop-overlay" role="status" aria-live="polite">
    <AppIcon name="upload" class="drop-icon" />
    <span>{{ t("drop.release") }}</span>
  </div>
</template>
