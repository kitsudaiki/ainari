<!-- SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<!--
Progress of the running uploads of the object store: the total progress and the files, which
failed. The uploads themselves are handled by the overview, which also hides the panel, when they
are finished.
-->
<template>
    <div class="object-upload-panel">
        <div class="object-upload-row">
            <ProgressBar :percentage="percentage" :label="label" />
            <button class="object-upload-button" @click="emit('abort')">Abort</button>
        </div>
        <ul v-if="failed.length > 0" class="object-upload-errors">
            <li v-for="upload in failed" :key="upload.path">{{ upload.path }}: {{ upload.error }}</li>
        </ul>
    </div>
</template>

<script lang="ts">
/** File, which is uploaded into the object store. */
export interface UploadItem {
    /** absolute path of the new file */
    path: string;
    file: File;
    /** bytes, which were already sent */
    loaded: number;
    state: "queued" | "running" | "done" | "error" | "aborted";
    /** message of a failed upload */
    error: string;
}
</script>

<script lang="ts" setup>
import { computed } from "vue";

import common from "@/common";
import ProgressBar from "@/components/progress_bar.vue";

interface Props {
    uploads: UploadItem[];
}
const props = defineProps<Props>();
const emit = defineEmits<{
    (e: "abort"): void;
}>();

const totalBytes = computed(() => props.uploads.reduce((sum, u) => sum + u.file.size, 0));
const loadedBytes = computed(() => props.uploads.reduce((sum, u) => sum + u.loaded, 0));
const failed = computed(() => props.uploads.filter((u) => u.state === "error"));
const percentage = computed(() =>
    totalBytes.value > 0 ? (loadedBytes.value / totalBytes.value) * 100 : 100,
);

const label = computed(() => {
    const done = props.uploads.filter((u) => u.state === "done").length;
    const size = `${common.formatFileSize(loadedBytes.value)} / ${common.formatFileSize(totalBytes.value)}`;
    return `${done} of ${props.uploads.length} files uploaded (${size})`;
});
</script>

<style scoped>
.object-upload-panel {
    margin-bottom: 0.5rem;
}

.object-upload-row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
}

/* the button has the same height like the progress-bar */
.object-upload-button {
    flex-shrink: 0;
    height: 1.5rem;
    padding: 0 0.6rem;
    box-sizing: border-box;
    background: none;
    border: 1px solid currentColor;
    border-radius: 0.3rem;
    color: inherit;
    cursor: pointer;
}

.object-upload-errors {
    font-size: 0.8rem;
    max-height: 6rem;
    overflow-y: auto;
}
</style>
