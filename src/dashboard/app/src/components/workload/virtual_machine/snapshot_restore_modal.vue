<!--
// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//     http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
-->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal snapshot-restore-modal">
            <div class="modal-topbar">
                <span>Restore snapshot</span>
            </div>
            <div class="modal-content">
                <p>
                    Creates a task, which resets the root-disk of the virtual
                    machine to the state of an existing snapshot. The virtual
                    machine is shut down, while its root-disk is replaced, and
                    booted again afterwards. All changes since the snapshot are
                    lost.
                </p>
                <p v-if="disk_type === 'VOLUME'">
                    The root-disk is a volume, so only snapshot-volumes can be
                    restored. The volume keeps its UUID and its name.
                </p>
                <br />
                <div class="field-row">
                    <label for="snapshot">Snapshot: </label>
                    <select
                        id="snapshot"
                        v-model="selectedSnapshotUuid"
                        class="select-dropdown"
                        :class="{ invalid_input: snapshotError }"
                    >
                        <option value="" disabled>Select a snapshot</option>
                        <option
                            v-for="snapshot in snapshots"
                            :key="snapshot.uuid"
                            :value="snapshot.uuid"
                        >
                            {{ snapshot.name }}
                        </option>
                    </select>
                </div>
                <p v-if="snapshotError" class="error-msg">
                    <template v-if="snapshots.length === 0">
                        No snapshots available.
                    </template>
                    <template v-else>A snapshot must be selected</template>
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
import { ref, onMounted } from "vue";

import { ryokan, sakura } from "@/api";
import type { DiskType } from "@/api";
import { handleAxiosError } from "@/handleAxiosError";

interface Props {
    virtual_machine_uuid: string | null;
    torii_address: string;
    /** kind of the root-disk, which decides between snapshot-images and snapshot-volumes */
    disk_type: DiskType;
    icons: { acceptIcon: string; cancelIcon: string };
}
const props = defineProps<Props>();
const emit = defineEmits<{
    (e: "accept"): void;
    (e: "cancel"): void;
}>();

const errorPopupMsg = ref<string>("");
const snapshotError = ref(false);
/** Snapshot, which can be selected, either an image or a volume */
interface Snapshot {
    uuid: string;
    name: string;
}
const snapshots = ref<Snapshot[]>([]);
const selectedSnapshotUuid = ref<string>("");

async function fetchSnapshots() {
    try {
        if (props.disk_type === "VOLUME") {
            // only a complete snapshot-volume can be restored
            snapshots.value = (await ryokan.listVolumes()).filter(
                (volume) => volume.is_snapshot && volume.volume_status === "AVAILABLE",
            );
        } else {
            // snapshots are images, but only the images, which are marked as snapshot, can be
            // restored
            snapshots.value = (await ryokan.listImages()).filter(
                (image) => image.is_snapshot,
            );
        }
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(
            err,
            "Failed to load snapshots",
        );
    }
}

async function handleAccept() {
    snapshotError.value = selectedSnapshotUuid.value === "";

    if (snapshotError.value || !props.virtual_machine_uuid) {
        return;
    }

    try {
        await sakura.createSnapshotRestoreTask(
            props.torii_address,
            props.virtual_machine_uuid,
            props.disk_type === "VOLUME"
                ? { volume_uuid: selectedSnapshotUuid.value }
                : { image_uuid: selectedSnapshotUuid.value },
        );

        emit("accept");
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(
            err,
            "Failed to create snapshot-restore-task",
        );
    }
}

function cancel() {
    emit("cancel");
}

onMounted(fetchSnapshots);
</script>

<style scoped>
.snapshot-restore-modal {
    width: 32rem;
}


.field-row {
    display: grid;
    grid-template-columns: 10rem 18rem; /* fixed input width */
    align-items: center;
}
</style>
