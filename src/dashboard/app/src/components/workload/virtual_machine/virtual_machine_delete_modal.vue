<!-- SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal virtual-machine-delete-modal">
            <div class="modal-topbar">
                <span>Delete virtual machine</span>
            </div>
            <div class="modal-content">
                <p>Are you sure you want to delete?</p>
                <strong>
                    Virtual machine: {{ virtual_machine?.uuid }}
                </strong>
            </div>

            <div class="modal-bottombar">
                <div class="modal-actions">
                    <button
                        class="icon-button"
                        @click="handleAccept(virtual_machine?.uuid)"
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
import type { VirtualMachineBasicResp } from "@/api";
import { handleAxiosError } from "@/handleAxiosError";

interface Props {
    virtual_machine: VirtualMachineBasicResp | null;
    icons: { acceptIcon: string; cancelIcon: string };
}
defineProps<Props>();
const emit = defineEmits<{
    (e: "accept"): void;
    (e: "cancel"): void;
}>();
const errorPopupMsg = ref<string>("");

async function handleAccept(virtual_machine_uuid: string | undefined) {
    if (!virtual_machine_uuid) return;
    try {
        await hanami.deleteVirtualMachine(virtual_machine_uuid);
        emit("accept");
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(
            err,
            "Failed to delete virtual machine",
        );
    }
}

function cancel() {
    emit("cancel");
}
</script>

<style scoped>
.virtual-machine-delete-modal {
    width: 30rem;
}
</style>
