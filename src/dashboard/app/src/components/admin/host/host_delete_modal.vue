<!-- SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal host-delete-modal">
            <div class="modal-topbar">
                <span>Delete {{ host_kind }}-host</span>
            </div>
            <div class="modal-content">
                <p>Are you sure you want to delete?</p>
                <strong>Host: {{ host?.name }}</strong>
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

import { hanami, ryokan } from "@/api";
import type { HostBasicResp } from "@/api";
import { handleAxiosError } from "@/handleAxiosError";

interface Props {
    host: HostBasicResp | null;
    /** The sakura-hosts are known by the hanami, the onsen-hosts by the ryokan. */
    host_kind: "sakura" | "onsen";
    icons: { acceptIcon: string; cancelIcon: string };
}
const props = defineProps<Props>();
const emit = defineEmits<{
    (e: "accept"): void;
    (e: "cancel"): void;
}>();
const errorPopupMsg = ref<string>("");

async function handleAccept() {
    if (!props.host) return;
    try {
        if (props.host_kind === "sakura") {
            await hanami.deleteSakuraHost(props.host.uuid);
        } else {
            await ryokan.deleteOnsenHost(props.host.uuid);
        }
        emit("accept");
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to delete host");
    }
}

function cancel() {
    emit("cancel");
}
</script>

<style scoped>
.host-delete-modal {
    width: 30rem;
}
</style>
