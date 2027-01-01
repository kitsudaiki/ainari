<!-- SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal object-delete-modal">
            <div class="modal-topbar">
                <span>Delete {{ entry.is_directory ? "directory" : "file" }}</span>
            </div>
            <div class="modal-content">
                <p>Are you sure you want to delete?</p>
                <strong>{{ entry.path }}</strong>
                <p v-if="entry.is_directory" class="error-msg">
                    The directory is deleted together with its whole content.
                </p>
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

import { ryokan } from "@/api";
import type { ObjectBasicResp } from "@/api";
import { handleAxiosError } from "@/handleAxiosError";

interface Props {
    entry: ObjectBasicResp;
    icons: { acceptIcon: string; cancelIcon: string };
}
const props = defineProps<Props>();
const emit = defineEmits<{
    (e: "accept"): void;
    (e: "cancel"): void;
}>();
const errorPopupMsg = ref<string>("");

async function handleAccept() {
    try {
        await ryokan.deleteObject(props.entry.path, props.entry.is_directory);
        emit("accept");
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to delete");
    }
}

function cancel() {
    emit("cancel");
}
</script>

<style scoped>
.object-delete-modal {
    width: 30rem;
}
</style>
