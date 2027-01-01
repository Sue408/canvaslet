<script setup lang="ts">
import { t } from "../i18n";
import { ui, type Page } from "../store/ui";
import AppIcon from "../ui/AppIcon.vue";

const items: Array<{ id: Page; icon: string; key: "nav.desktop" | "nav.performance" | "nav.components" | "nav.logs" | "nav.settings" }> = [
  { id: "desktop", icon: "monitor", key: "nav.desktop" },
  { id: "performance", icon: "activity", key: "nav.performance" },
  { id: "components", icon: "layers", key: "nav.components" },
  { id: "logs", icon: "list", key: "nav.logs" },
  { id: "settings", icon: "settings", key: "nav.settings" },
];
</script>

<template>
  <aside class="sidebar" :aria-label="t('aria.mainNav')">
    <div class="side-brand">
      <span class="brand-mark">
        <svg viewBox="0 0 28 28" fill="none" aria-hidden="true">
          <rect
            x="1"
            y="1"
            width="26"
            height="26"
            rx="6.5"
            fill="var(--surface-2)"
            stroke="var(--border-strong)"
            stroke-width="1"
          />
          <path
            d="M16.5 8.5 H12.5 A5.5 5.5 0 0 0 12.5 19.5 H16.5"
            stroke="currentColor"
            stroke-width="2.8"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <path d="M20.5 9.8 V13.6" stroke="var(--accent)" stroke-width="2.8" stroke-linecap="round" />
          <circle cx="20.5" cy="18.5" r="1.5" fill="var(--accent)" />
        </svg>
      </span>
      <span class="brand-name">Canvaslet</span>
    </div>

    <nav class="nav">
      <button
        v-for="item in items"
        :key="item.id"
        class="nav-item"
        type="button"
        :aria-current="ui.page === item.id ? 'page' : undefined"
        :aria-label="t(item.key)"
        @click="ui.page = item.id"
      >
        <AppIcon :name="item.icon" />
        <span>{{ t(item.key) }}</span>
      </button>
    </nav>

    <div class="sidebar-foot">
      <slot name="foot" />
    </div>
  </aside>
</template>
