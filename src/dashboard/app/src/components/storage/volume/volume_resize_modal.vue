<!--
// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//         http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
-->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal volume-resize-modal">
            <div class="modal-topbar">
                <span>Resize volume</span>
            </div>

            <div class="modal-content">
                <p>
                    A volume can only grow. The file-system within the volume has to be grown
                    within the virtual machine afterwards.
                </p>
                <div class="field-row">
                    <label for="volume-new-size">New size (GiB): </label>
                    <input
                        id="volume-new-size"
                        class="number-input"
                        v-model.number="newSize"
                        type="number"
                        :min="currentSize + 1"
                        :class="{ invalid_input: sizeError }"
                    />
                </div>
                <p v-if="sizeError" class="error-msg">
                    New size must be bigger than {{ currentSize }} GiB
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
import type { VolumeBasicResp } from "@/api";
import { handleAxiosError } from "@/handleAxiosError";

interface Props {
    volume: VolumeBasicResp | null;
    icons: { acceptIcon: string; cancelIcon: string };
}
const props = defineProps<Props>();
const emit = defineEmits<{
    (e: "accept"): void;
    (e: "cancel"): void;
}>();

const currentSize = props.volume?.size ?? 0;
const newSize = ref<number>(currentSize + 1);
const errorPopupMsg = ref<string>("");
const sizeError = ref(false);

async function handleAccept() {
    if (!props.volume) return;
    sizeError.value = !Number.isInteger(newSize.value) || newSize.value <= currentSize;
    if (sizeError.value) {
        return;
    }
    try {
        await ryokan.resizeVolume(props.volume.uuid, { size: newSize.value });
        emit("accept");
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to resize volume");
    }
}

function cancel() {
    emit("cancel");
}
</script>

<style scoped>
.volume-resize-modal {
    width: 30em;
}

.field-row {
    display: grid;
    grid-template-columns: 15rem 10rem;
    align-items: center;
}

.number-input {
    width: 7rem;
}
</style>
