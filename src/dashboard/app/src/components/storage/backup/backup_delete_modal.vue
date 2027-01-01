<!-- SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal backup-delete-modal">
            <div class="modal-topbar">
                <span>Delete backup</span>
            </div>
            <div class="modal-content">
                <p>
                    Are you sure you want to delete the backup? All its files are
                    deleted and it can't be restored anymore.
                </p>
                <strong>Backup: {{ backup?.name }} ({{ backup?.uuid }})</strong>
            </div>

            <div class="modal-bottombar">
                <div class="modal-actions">
                    <button class="icon-button" @click="handleAccept">
                        <img :src="icons.acceptIcon" alt="Accept" />
                    </button>
                    <button class="icon-button" @click="cancel">
                        <img :src="icons.cancelIcon" alt="Cancel" />
                    </button>
                </div>
            </div>
        </div>
    </div>
    <div v-if="errorPopupMsg" class="error-popup">
        <button class="error-close-btn" @click="errorPopupMsg = ''">✕</button>
        {{ errorPopupMsg }}
    </div>
</template>

<script lang="ts" setup>
import { ref } from "vue";

import { isekai } from "@/api";
import type { BackupResp } from "@/api";
import { handleAxiosError } from "@/handleAxiosError";

interface Props {
    backup: BackupResp | null;
    icons: { acceptIcon: string; cancelIcon: string };
}
const props = defineProps<Props>();
const emit = defineEmits<{
    (e: "accept"): void;
    (e: "cancel"): void;
}>();
const errorPopupMsg = ref<string>("");

async function handleAccept() {
    if (!props.backup) return;
    try {
        await isekai.deleteBackup(props.backup.uuid);
        emit("accept");
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to delete backup");
    }
}

function cancel() {
    emit("cancel");
}
</script>

<style scoped>
.backup-delete-modal {
    width: 32rem;
}
</style>
