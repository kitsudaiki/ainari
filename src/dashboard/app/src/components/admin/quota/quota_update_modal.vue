<!-- SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div class="modal-overlay" @click.self="cancel">
        <div class="modal quota-update-modal">
            <div class="modal-topbar">
                <span>Update quota of project: {{ quota?.project_id }}</span>
            </div>

            <div class="modal-content">
                <template v-for="field in fields" :key="field.key">
                    <div class="field-row">
                        <label :for="field.key">{{ field.label }}: </label>
                        <input
                            class="number-input"
                            :id="field.key"
                            v-model.number="values[field.key]"
                            type="number"
                            :min="0"
                            :class="{ invalid_input: errors[field.key] }"
                        />
                    </div>
                    <p v-if="errors[field.key]" class="error-msg">
                        Maximum quota must be a positive number
                    </p>
                    <br />
                </template>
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

import { miko } from "@/api";
import type { QuotaBasicResp, QuotaSetReq } from "@/api";
import { handleAxiosError } from "@/handleAxiosError";

interface Props {
    quota: QuotaBasicResp | null;
    icons: { acceptIcon: string; cancelIcon: string };
}
const props = defineProps<Props>();
const emit = defineEmits<{
    (e: "accept"): void;
    (e: "cancel"): void;
}>();

const errorPopupMsg = ref<string>("");

// all fields of `QuotaSetReq`, so that adding a new quota-field on the server-side
// only needs one more entry here
const fields: { key: keyof QuotaSetReq; label: string }[] = [
    { key: "max_virtual_machine", label: "Maximum Virtual Machines" },
    { key: "max_image", label: "Maximum Images" },
    { key: "max_secret", label: "Maximum Secrets" },
    { key: "max_network", label: "Maximum Networks" },
    { key: "max_floating_ip", label: "Maximum Floating IPs" },
    { key: "max_volume", label: "Maximum Volumes" },
    { key: "max_volume_size", label: "Maximum Size of all Volumes (GiB)" },
    { key: "max_object", label: "Maximum Files and Directories" },
    { key: "max_object_size", label: "Maximum Size of all Files (GiB)" },
];

// the values are edited on a copy, so that a cancel leaves the table untouched
const values = reactive<QuotaSetReq>({
    max_virtual_machine: props.quota?.max_virtual_machine ?? 0,
    max_image: props.quota?.max_image ?? 0,
    max_secret: props.quota?.max_secret ?? 0,
    max_network: props.quota?.max_network ?? 0,
    max_floating_ip: props.quota?.max_floating_ip ?? 0,
    max_volume: props.quota?.max_volume ?? 0,
    max_volume_size: props.quota?.max_volume_size ?? 0,
    max_object: props.quota?.max_object ?? 0,
    max_object_size: props.quota?.max_object_size ?? 0,
});

const errors = reactive<Record<keyof QuotaSetReq, boolean>>({
    max_virtual_machine: false,
    max_image: false,
    max_secret: false,
    max_network: false,
    max_floating_ip: false,
    max_volume: false,
    max_volume_size: false,
    max_object: false,
    max_object_size: false,
});

async function handleAccept() {
    if (!props.quota) return;

    let hasError = false;
    for (const field of fields) {
        errors[field.key] = values[field.key] < 0;
        hasError = hasError || errors[field.key];
    }

    if (hasError) {
        return;
    }

    try {
        await miko.setQuota(props.quota.project_id, { ...values });
        emit("accept");
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to update quota");
    }
}

function cancel() {
    emit("cancel");
}
</script>

<style scoped>
.quota-update-modal {
    width: 40rem;
}


.field-row {
    display: grid;
    grid-template-columns: 15rem 15rem; /* fixed input width */
    align-items: center;
    align-self: center;
}

.number-input {
    width: 5rem;
}
</style>
