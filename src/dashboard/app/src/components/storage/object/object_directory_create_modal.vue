<!-- SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal object-directory-create-modal">
            <div class="modal-topbar">
                <span>New directory</span>
            </div>
            <div class="modal-content">
                <p>Directory in {{ directory }}</p>
                <input
                    v-model="name"
                    type="text"
                    placeholder="Name"
                    :class="{ invalid_input: error }"
                    @keyup.enter="handleAccept"
                />
                <p v-if="error" class="error-msg">{{ error }}</p>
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
import { handleAxiosError } from "@/handleAxiosError";
import { childPath, nameError } from "./object_path";

interface Props {
    /** directory, in which the new directory is created */
    directory: string;
    icons: { acceptIcon: string; cancelIcon: string };
}
const props = defineProps<Props>();
const emit = defineEmits<{
    (e: "accept"): void;
    (e: "cancel"): void;
}>();

const name = ref("");
const error = ref<string | null>(null);
const errorPopupMsg = ref<string>("");

async function handleAccept() {
    error.value = nameError(name.value);
    if (error.value) return;
    try {
        await ryokan.createObjectDirectory(childPath(props.directory, name.value));
        emit("accept");
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to create directory");
    }
}

function cancel() {
    emit("cancel");
}
</script>

<style scoped>
.object-directory-create-modal {
    width: 30rem;
}
</style>
