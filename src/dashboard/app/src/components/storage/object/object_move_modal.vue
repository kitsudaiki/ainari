<!-- SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal object-move-modal">
            <div class="modal-topbar">
                <span>Move / Rename</span>
            </div>
            <div class="modal-content">
                <p>{{ entry.path }}</p>
                <input
                    v-model="name"
                    type="text"
                    placeholder="New name"
                    :class="{ invalid_input: error }"
                />
                <p v-if="error" class="error-msg">{{ error }}</p>

                <!-- picker of the target directory -->
                <p>Target directory: <strong>{{ target }}</strong></p>
                <ul class="object-move-picker">
                    <li v-if="target !== '/'">
                        <a href="#" @click.prevent="browse(parentPath(target))">
                            <i class="pi pi-arrow-up"></i> ..
                        </a>
                    </li>
                    <li v-for="directory in directories" :key="directory.uuid">
                        <a href="#" @click.prevent="browse(directory.path)">
                            <i class="pi pi-folder"></i> {{ directory.name }}
                        </a>
                    </li>
                </ul>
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
import { ref, onMounted } from "vue";

import { ryokan } from "@/api";
import type { ObjectBasicResp } from "@/api";
import { handleAxiosError } from "@/handleAxiosError";
import { childPath, nameError, parentPath } from "./object_path";

interface Props {
    entry: ObjectBasicResp;
    icons: { acceptIcon: string; cancelIcon: string };
}
const props = defineProps<Props>();
const emit = defineEmits<{
    (e: "accept"): void;
    (e: "cancel"): void;
}>();

const name = ref(props.entry.name);
const target = ref(parentPath(props.entry.path));
const directories = ref<ObjectBasicResp[]>([]);
const error = ref<string | null>(null);
const errorPopupMsg = ref<string>("");

/** Shows the directories of another directory in the picker. */
async function browse(path: string) {
    try {
        const directory = await ryokan.getObject(path);
        target.value = path;
        // a directory can't be moved into itself
        directories.value = directory.entries.filter(
            (child) => child.is_directory && child.uuid !== props.entry.uuid,
        );
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to load directory");
    }
}

async function handleAccept() {
    error.value = nameError(name.value);
    if (error.value) return;
    try {
        await ryokan.moveObject(props.entry.path, childPath(target.value, name.value));
        emit("accept");
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to move");
    }
}

function cancel() {
    emit("cancel");
}

onMounted(() => browse(target.value));
</script>

<style scoped>
.object-move-modal {
    width: 35rem;
}

.object-move-picker {
    list-style: none;
    max-height: 12rem;
    overflow-y: auto;
    padding-left: 0;
}

.object-move-picker a {
    color: inherit;
}
</style>
