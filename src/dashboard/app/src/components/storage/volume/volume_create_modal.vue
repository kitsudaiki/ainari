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
        <div class="modal volume-create-modal">
            <div class="modal-topbar">
                <span>Create volume</span>
            </div>

            <div class="modal-content">
                <div>
                    <input
                        v-model="form.name"
                        type="text"
                        placeholder="Name"
                        :class="{ invalid_input: nameError }"
                    />
                    <p v-if="nameError" class="error-msg">
                        Name must be between 4 and 127 characters
                    </p>
                </div>
                <br />
                <div class="field-row">
                    <label for="volume-size">Size (GiB): </label>
                    <input
                        id="volume-size"
                        class="number-input"
                        v-model.number="form.size"
                        type="number"
                        :min="1"
                        :class="{ invalid_input: sizeError }"
                    />
                </div>
                <p v-if="sizeError" class="error-msg">
                    Size must be between 1 and {{ MAX_VOLUME_SIZE }} GiB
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
import { ref, reactive } from "vue";

import { ryokan } from "@/api";
import { handleAxiosError } from "@/handleAxiosError";

/** Maximum size of a single volume in GiB, like `MAX_VOLUME_SIZE` of ryokan */
const MAX_VOLUME_SIZE = 65536;

interface Props {
    icons: { acceptIcon: string; cancelIcon: string };
}
defineProps<Props>();
const emit = defineEmits<{
    (e: "accept"): void;
    (e: "cancel"): void;
}>();

const form = reactive({
    name: "",
    size: 10,
});

const errorPopupMsg = ref<string>("");
const nameError = ref(false);
const sizeError = ref(false);

async function handleAccept() {
    nameError.value = form.name.length < 4 || form.name.length > 127;
    sizeError.value =
        !Number.isInteger(form.size) || form.size < 1 || form.size > MAX_VOLUME_SIZE;
    if (nameError.value || sizeError.value) {
        return;
    }
    try {
        await ryokan.createVolume({ name: form.name, size: form.size });
        emit("accept");
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to create volume");
    }
}

function cancel() {
    emit("cancel");
}
</script>

<style scoped>
.volume-create-modal {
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
