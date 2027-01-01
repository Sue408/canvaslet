<script setup lang="ts">
import { computed, ref } from "vue";
import type { LibrarySet } from "../api/contract";
import { t } from "../i18n";
import { openFolder, rescanSets, snapshot } from "../store/engine";
import { openDialog, toastError, ui } from "../store/ui";
import AppIcon from "../ui/AppIcon.vue";
import EmptyState from "../ui/EmptyState.vue";
import UiButton from "../ui/UiButton.vue";
import UiSearch from "../ui/UiSearch.vue";
import SetCard from "./SetCard.vue";

const library = computed(() => snapshot.value?.library ?? []);
const rescanning = ref(false);

const filtered = computed(() => {
  const query = ui.setQuery.trim().toLowerCase();
  if (!query) return library.value;
  return library.value.filter(
    (item) => item.name.toLowerCase().includes(query) || item.entry.toLowerCase().includes(query),
  );
});

async function rescan(): Promise<void> {
  if (rescanning.value) return;
  rescanning.value = true;
  try {
    await rescanSets();
  } catch (error) {
    toastError(error);
  } finally {
    rescanning.value = false;
  }
}

async function openFolderFor(item: LibrarySet): Promise<void> {
  try {
    await openFolder("set", item.name);
  } catch (error) {
    toastError(error);
  }
}

function remove(item: LibrarySet): void {
  openDialog({ kind: "confirm-delete-set", set: item });
}
</script>

<template>
  <section class="view" :aria-label="t('nav.components')">
    <header class="page-head">
      <h1 class="page-title">{{ t("nav.components") }}</h1>
    </header>
    <div class="view-scroll">
      <div class="toolbar">
        <UiSearch
          v-model="ui.setQuery"
          :label="t('search.components')"
          :placeholder="t('search.componentsPlaceholder')"
        />
        <span class="result-count">{{ t("library.count", { n: filtered.length }) }}</span>
        <UiButton
          variant="secondary"
          icon-only
          :aria-label="t('action.rescan')"
          :title="t('action.rescan')"
          :disabled="rescanning"
          @click="rescan"
        >
          <AppIcon name="refresh" />
        </UiButton>
      </div>

      <EmptyState
        v-if="library.length === 0"
        icon="folder"
        :title="t('components.emptyTitle')"
        :hint="t('components.emptyHint')"
      />
      <EmptyState
        v-else-if="filtered.length === 0"
        icon="search"
        :title="t('components.noMatch')"
      />
      <div v-else class="library-grid">
        <SetCard
          v-for="item in filtered"
          :key="item.entry"
          :set="item"
          @open="openFolderFor(item)"
          @delete="remove(item)"
        />
      </div>
    </div>
  </section>
</template>
