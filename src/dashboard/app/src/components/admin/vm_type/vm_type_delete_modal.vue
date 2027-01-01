<!-- SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal vm-type-delete-modal">
            <div class="modal-topbar">
                <span>Delete vm-type</span>
            </div>
            <div class="modal-content">
                <p>Are you sure you want to delete?</p>
                <strong
                    >VM-Type: {{ vmType?.name }} ({{ vmType?.uuid }})</strong
                >
            </div>

            <div class="modal-bottombar">
                <div class="modal-actions">
                    <button
                        class="icon-button"
                        @click="handleAccept(vmType?.uuid)"
                    >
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

import { hanami } from "@/api";
import type { VmTypeBasicResp } from "@/api";
import { handleAxiosError } from "@/handleAxiosError";

interface Props {
    vmType: VmTypeBasicResp | null;
    icons: { acceptIcon: string; cancelIcon: string };
}
defineProps<Props>();
const emit = defineEmits<{
    (e: "accept"): void;
    (e: "cancel"): void;
}>();
const errorPopupMsg = ref<string>("");

async function handleAccept(uuid: string | undefined) {
    if (!uuid) return;
    try {
        await hanami.deleteVmType(uuid);

        emit("accept");
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to delete vm-type");
    }
}

function cancel() {
    emit("cancel");
}
</script>

<style scoped>
.vm-type-delete-modal {
    width: 30rem;
}
</style>
