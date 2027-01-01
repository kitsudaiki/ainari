<!-- SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal object-public-modal">
            <div class="modal-topbar">
                <span>Public access</span>
            </div>
            <div class="modal-content">
                <p>{{ entry.path }}</p>
                <label class="checkbox-label">
                    <input type="checkbox" v-model="isPublic" :disabled="saving" />
                    Everyone can read it without account
                </label>
                <p v-if="entry.is_directory" class="error-msg">
                    A public directory makes its whole content public, also the files, which are
                    added later.
                </p>
                <p v-if="!entry.is_public && entry.public_url" class="hint-msg">
                    It is already public, because one of its directories is public.
                </p>
                <div v-if="publicUrl" class="object-public-url">
                    <input type="text" readonly :value="publicUrl" />
                    <button class="object-copy-button" title="Copy address" @click="copyUrl">
                        <i class="pi pi-copy"></i>
                    </button>
                </div>
            </div>
            <div class="modal-bottombar">
                <div class="modal-actions">
                    <button class="icon-button" :disabled="saving" @click="handleAccept">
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
    (e: "changed"): void;
    (e: "cancel"): void;
}>();

const isPublic = ref(props.entry.is_public);
const publicUrl = ref<string | null>(props.entry.public_url);
const saving = ref(false);
const errorPopupMsg = ref<string>("");

async function handleAccept() {
    saving.value = true;
    try {
        // the files are re-encrypted, which can take a while for big directories
        const changed = await ryokan.setObjectPublic(props.entry.path, isPublic.value);
        publicUrl.value = changed.public_url;
        emit("changed");
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to change the public access");
    } finally {
        saving.value = false;
    }
}

async function copyUrl() {
    if (publicUrl.value) {
        await navigator.clipboard.writeText(publicUrl.value);
    }
}

function cancel() {
    emit("cancel");
}
</script>

<style scoped>
.object-public-modal {
    width: 35rem;
}

.hint-msg {
    font-size: 0.8rem;
    opacity: 0.7;
}

.object-public-url {
    display: flex;
    gap: 0.5rem;
    margin-top: 0.5rem;
}

.object-public-url input {
    flex: 1;
}

.object-copy-button {
    min-width: 3.5rem;
    background: none;
    border: 1px solid currentColor;
    border-radius: 0.3rem;
    color: inherit;
    cursor: pointer;
}
</style>
