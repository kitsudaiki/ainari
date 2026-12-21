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
        <div class="modal virtual-machine-create-modal">
            <div class="modal-topbar">
                <span>Create virtual machine</span>
            </div>
            <div class="modal-content">
                <div>
                    <input
                        v-model="form.name"
                        type="text"
                        placeholder="Name"
                        :disabled="reservedVirtualMachine !== null"
                        :class="{ invalid_input: nameError }"
                    />
                    <p v-if="nameError" class="error-msg">
                        Name must be at least 4 characters
                    </p>
                </div>
                <br />
                <div class="field-row">
                    <label for="vmType">VM-type: </label>
                    <select
                        id="vmType"
                        v-model="form.vm_type_uuid"
                        class="select-dropdown"
                        :disabled="reservedVirtualMachine !== null"
                        :class="{ invalid_input: vmTypeError }"
                    >
                        <option value="" disabled>
                            Select a vm-type (name | cores | memory in MiB | disk in GiB)
                        </option>
                        <option
                            v-for="vmType in vmTypes"
                            :key="vmType.uuid"
                            :value="vmType.uuid"
                        >
                            {{ vmType.name }} | {{ vmType.number_of_cores }} |
                            {{ vmType.amount_of_memory }} |
                            {{ vmType.disk_size }}
                        </option>
                    </select>
                </div>
                <p v-if="vmTypeError" class="error-msg">
                    <template v-if="vmTypes.length === 0">
                        No vm-types available. An admin has to create one first.
                    </template>
                    <template v-else>A vm-type must be selected</template>
                </p>
                <br />
                <div class="field-row">
                    <label for="network">Network: </label>
                    <select
                        id="network"
                        v-model="form.network_uuid"
                        class="select-dropdown"
                        :disabled="reservedVirtualMachine !== null"
                        :class="{ invalid_input: networkError }"
                    >
                        <option value="" disabled>Select a network</option>
                        <option
                            v-for="network in networks"
                            :key="network.uuid"
                            :value="network.uuid"
                        >
                            {{ network.name }} ({{ network.subnet }})
                        </option>
                    </select>
                </div>
                <p v-if="networkError" class="error-msg">
                    <template v-if="networks.length === 0">
                        No networks available. Create one under Network first.
                    </template>
                    <template v-else>A network must be selected</template>
                </p>
                <br />
                <div>
                    <!-- only hosts, which are isolated for the project, are used then -->
                    <label class="checkbox-label">
                        <input
                            type="checkbox"
                            v-model="form.isolated_host"
                            :disabled="reservedVirtualMachine !== null"
                        />
                        Isolated host
                    </label>
                </div>
                <br />
                <div class="field-row">
                    <label for="disk">Root-disk: </label>
                    <select
                        id="disk"
                        v-model="form.disk"
                        class="select-dropdown"
                        :disabled="reservedVirtualMachine !== null"
                    >
                        <option value="LOCAL">Local disk of the vm-type</option>
                        <option value="NEW_VOLUME">New volume</option>
                        <option value="EXISTING_VOLUME">Existing volume</option>
                    </select>
                </div>
                <template v-if="form.disk === 'NEW_VOLUME'">
                    <br />
                    <div class="field-row">
                        <label for="volumeSize">Volume size (GiB): </label>
                        <input
                            id="volumeSize"
                            class="number-input"
                            v-model.number="form.volume_size"
                            type="number"
                            :min="1"
                            :disabled="createdVolumeUuid !== null"
                            :class="{ invalid_input: volumeSizeError }"
                        />
                    </div>
                    <p v-if="volumeSizeError" class="error-msg">
                        Size of the volume must be at least 1 GiB
                    </p>
                </template>
                <template v-if="form.disk === 'EXISTING_VOLUME'">
                    <br />
                    <div class="field-row">
                        <label for="volume">Volume: </label>
                        <select
                            id="volume"
                            v-model="selectedVolumeUuid"
                            class="select-dropdown"
                            :disabled="reservedVirtualMachine !== null"
                            :class="{ invalid_input: volumeError }"
                        >
                            <option value="" disabled>Select a volume</option>
                            <option
                                v-for="volume in availableVolumes"
                                :key="volume.uuid"
                                :value="volume.uuid"
                            >
                                {{ volume.name }} ({{ volume.size }} GiB)
                            </option>
                        </select>
                    </div>
                    <p v-if="volumeError" class="error-msg">
                        <template v-if="availableVolumes.length === 0">
                            No volume is available. Create one under Storage first.
                        </template>
                        <template v-else>A volume must be selected</template>
                    </p>
                </template>
                <br />
                <div v-if="needsImage" class="field-row">
                    <label for="image">Image: </label>
                    <select
                        id="image"
                        v-model="selectedImageUuid"
                        class="select-dropdown"
                        :class="{ invalid_input: imageError }"
                    >
                        <option value="" disabled>Select an image</option>
                        <!-- images, which are still uploaded or encrypted, can not be used yet -->
                        <option
                            v-for="image in images"
                            :key="image.uuid"
                            :value="image.uuid"
                            :disabled="image.image_status !== 'READY'"
                        >
                            {{ image.name }}
                            {{
                                image.image_status !== "READY"
                                    ? `(${image.image_status})`
                                    : ""
                            }}
                        </option>
                    </select>
                </div>
                <p v-if="needsImage && imageError" class="error-msg">
                    <template v-if="images.length === 0">
                        No images available. Upload one under Storage first.
                    </template>
                    <template v-else-if="!images.some((i) => i.image_status === 'READY')">
                        No image is ready yet. Wait until the upload is finished.
                    </template>
                    <template v-else>An image must be selected</template>
                </p>
                <p v-if="!needsImage" class="hint">
                    The virtual machine boots from the content of the used volume.
                </p>
                <br />
                <div class="field-row">
                    <label for="publicKey">Public-key: </label>
                    <select
                        id="publicKey"
                        v-model="selectedPublicKeyUuid"
                        class="select-dropdown"
                        :class="{ invalid_input: publicKeyError }"
                    >
                        <option value="" disabled>Select a public-key</option>
                        <option
                            v-for="publicKey in publicKeys"
                            :key="publicKey.uuid"
                            :value="publicKey.uuid"
                        >
                            {{ publicKey.name }} ({{ publicKey.fingerprint }})
                        </option>
                    </select>
                </div>
                <p v-if="publicKeyError" class="error-msg">
                    <template v-if="publicKeys.length === 0">
                        No public-keys available. Upload one under Security
                        first.
                    </template>
                    <template v-else>A public-key must be selected</template>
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
import { ref, reactive, computed, watch, onMounted } from "vue";

import { hanami, omamori, ryokan, sakura } from "@/api";
import type {
    ImageBasicResp,
    NetworkBasicResp,
    PublicKeyBasicResp,
    VirtualMachineResp,
    VmTypeBasicResp,
    VolumeBasicResp,
} from "@/api";
import { handleAxiosError } from "@/handleAxiosError";

interface Props {
    icons: { acceptIcon: string; cancelIcon: string };
}
defineProps<Props>();
const emit = defineEmits<{
    (e: "accept", virtual_machine_uuid: string): void;
    (e: "reserved"): void;
    (e: "cancel"): void;
}>();

const errorPopupMsg = ref<string>("");
const nameError = ref(false);
const vmTypeError = ref(false);
const networkError = ref(false);
const imageError = ref(false);
const publicKeyError = ref(false);
const volumeSizeError = ref(false);
const volumeError = ref(false);

const vmTypes = ref<VmTypeBasicResp[]>([]);
const networks = ref<NetworkBasicResp[]>([]);
const images = ref<ImageBasicResp[]>([]);
const publicKeys = ref<PublicKeyBasicResp[]>([]);
const selectedImageUuid = ref<string>("");
const selectedPublicKeyUuid = ref<string>("");
const volumes = ref<VolumeBasicResp[]>([]);
const selectedVolumeUuid = ref<string>("");
// true, if the selected existing volume was already used, so it contains a system
const selectedVolumeInitialized = ref(false);
// volume, which was created by this dialog, so a retry uses it again
const createdVolumeUuid = ref<string | null>(null);

// only a volume, which is not used and no snapshot, can be the root-disk
const availableVolumes = computed(() =>
    volumes.value.filter(
        (volume) => volume.volume_status === "AVAILABLE" && !volume.is_snapshot,
    ),
);
// a used volume already contains the system of the virtual machine
const needsImage = computed(
    () => form.disk !== "EXISTING_VOLUME" || !selectedVolumeInitialized.value,
);

const form = reactive({
    name: "",
    // defines the number of cores, the memory and the disk-size
    vm_type_uuid: "",
    network_uuid: "",
    // place the virtual machine only on a host, which is isolated for the project
    isolated_host: false,
    // local disk with the size of the vm-type, a new volume or an existing volume
    disk: "LOCAL" as "LOCAL" | "NEW_VOLUME" | "EXISTING_VOLUME",
    volume_size: 10,
});

watch(selectedVolumeUuid, async (uuid) => {
    selectedVolumeInitialized.value = false;
    if (!uuid) return;
    try {
        selectedVolumeInitialized.value = (await ryokan.getVolume(uuid)).is_initialized;
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to load volume");
    }
});

// Set as soon as the reserve-call was successful. If the following create-call fails,
// a retry only repeats the create-call instead of reserving another virtual machine.
const reservedVirtualMachine = ref<VirtualMachineResp | null>(null);

async function fetchSelectableResources() {
    try {
        vmTypes.value = await hanami.listVmTypes();
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to load vm-types");
    }

    try {
        networks.value = await hanami.listNetworks();
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to load networks");
    }

    try {
        images.value = await ryokan.listImages();
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to load images");
    }

    try {
        volumes.value = await ryokan.listVolumes();
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to load volumes");
    }

    try {
        publicKeys.value = await omamori.listPublicKeys();
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(
            err,
            "Failed to load public-keys",
        );
    }
}

async function handleAccept() {
    nameError.value = form.name.length < 4;
    vmTypeError.value = form.vm_type_uuid === "";
    networkError.value = form.network_uuid === "";
    imageError.value = needsImage.value && selectedImageUuid.value === "";
    publicKeyError.value = selectedPublicKeyUuid.value === "";
    volumeSizeError.value =
        form.disk === "NEW_VOLUME" &&
        (!Number.isInteger(form.volume_size) || form.volume_size < 1);
    volumeError.value = form.disk === "EXISTING_VOLUME" && selectedVolumeUuid.value === "";

    if (
        nameError.value ||
        vmTypeError.value ||
        networkError.value ||
        imageError.value ||
        publicKeyError.value ||
        volumeSizeError.value ||
        volumeError.value
    ) {
        return;
    }

    // a new volume is created first, so the virtual machine is only reserved, if it exists
    if (form.disk === "NEW_VOLUME" && createdVolumeUuid.value === null) {
        try {
            const volume = await ryokan.createVolume({
                name: `${form.name}-root`,
                size: form.volume_size,
            });
            createdVolumeUuid.value = volume.uuid;
        } catch (err) {
            errorPopupMsg.value = handleAxiosError(err, "Failed to create volume");
            return;
        }
    }
    const volumeUuid =
        form.disk === "NEW_VOLUME"
            ? createdVolumeUuid.value
            : form.disk === "EXISTING_VOLUME"
              ? selectedVolumeUuid.value
              : null;

    // reserve the virtual machine on one of the sakura-hosts
    if (reservedVirtualMachine.value === null) {
        try {
            reservedVirtualMachine.value = await hanami.reserveVirtualMachine({
                name: form.name,
                vm_type_uuid: form.vm_type_uuid,
                disk_type: volumeUuid === null ? "LOCAL" : "VOLUME",
                network_uuid: form.network_uuid,
                isolated_host: form.isolated_host,
            });
            emit("reserved");
        } catch (err) {
            errorPopupMsg.value = handleAxiosError(
                err,
                "Failed to reserve virtual machine",
            );
            await deleteCreatedVolume();
            return;
        }
    }

    // install image and public-key in the reserved virtual machine and boot it
    const virtualMachine = reservedVirtualMachine.value;
    if (virtualMachine === null) return;
    try {
        await sakura.createVirtualMachine(virtualMachine.torii_address, {
            vm_uuid: virtualMachine.uuid,
            image_uuid: needsImage.value ? selectedImageUuid.value : undefined,
            public_key_uuid: selectedPublicKeyUuid.value,
            volume_uuid: volumeUuid ?? undefined,
        });

        emit("accept", virtualMachine.uuid);
    } catch (err) {
        errorPopupMsg.value =
            handleAxiosError(err, "Failed to deploy virtual machine") +
            ` (virtual machine '${virtualMachine.uuid}' is still reserved` +
            " and has to be deleted manually, or retry the deployment)";
    }
}

/** Deletes the volume, which was created by this dialog for a virtual machine, which couldn't be
 * reserved. An existing volume, which was selected, is never deleted. */
async function deleteCreatedVolume() {
    if (createdVolumeUuid.value === null) return;
    try {
        await ryokan.deleteVolume(createdVolumeUuid.value);
        createdVolumeUuid.value = null;
    } catch {
        errorPopupMsg.value += ` (the new volume '${createdVolumeUuid.value}' has to be deleted manually)`;
    }
}

function cancel() {
    emit("cancel");
}

onMounted(fetchSelectableResources);
</script>

<style scoped>
.virtual-machine-create-modal {
    min-width: 34rem;
}


.field-row {
    display: grid;
    grid-template-columns: 15rem 20rem; /* fixed input width */
    align-items: center;
}

.number-input {
    width: 8rem;
}

.hint {
    font-size: 0.9em;
    opacity: 0.8;
}
</style>
