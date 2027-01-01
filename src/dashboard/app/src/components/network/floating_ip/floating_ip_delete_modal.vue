<!-- SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal floating-ip-delete-modal">
            <div class="modal-topbar">
                <span>Delete floating IP</span>
            </div>
            <div class="modal-content">
                <p>Are you sure you want to delete?</p>
                <strong>Floating IP: {{ floating_ip?.floating_ip }}</strong>
            </div>

            <div class="modal-bottombar">
                <div class="modal-actions">
                    <button
                        class="icon-button"
                        @click="handleAccept(floating_ip?.uuid)"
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
import type { FloatingIpBasicResp } from "@/api";
import { handleAxiosError } from "@/handleAxiosError";

interface Props {
    floating_ip: FloatingIpBasicResp | null;
    icons: { acceptIcon: string; cancelIcon: string };
}
defineProps<Props>();
const emit = defineEmits<{
    (e: "accept"): void;
    (e: "cancel"): void;
}>();
const errorPopupMsg = ref<string>("");

async function handleAccept(floating_ip_uuid: string | undefined) {
    if (!floating_ip_uuid) return;
    try {
        await hanami.deleteFloatingIp(floating_ip_uuid);
        emit("accept");
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(
            err,
            "Failed to delete floating IP",
        );
    }
}

function cancel() {
    emit("cancel");
}
</script>

<style scoped>
.floating-ip-delete-modal {
    width: 30rem;
}
</style>
