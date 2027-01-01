<!-- SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

<template>
    <div
        class="card object-card"
        :class="{ dragging }"
        @dragover.prevent="dragging = true"
        @dragleave.self="dragging = false"
        @drop.prevent="handleDrop"
    >
        <div class="card-label">Files</div>
        <div class="card-content">
            <!-- toolbar -->
            <div class="object-toolbar">
                <div class="object-breadcrumb">
                    <span v-for="(crumb, index) in crumbs" :key="crumb.path">
                        <a href="#" @click.prevent="openDirectory(crumb.path)">{{ crumb.name }}</a>
                        <span v-if="index > 0 && index < crumbs.length - 1"> / </span>
                    </span>
                </div>
                <div class="object-actions">
                    <label class="checkbox-label" title="Replace existing files with the same name">
                        <input type="checkbox" v-model="overwrite" />
                        Overwrite
                    </label>
                    <button class="object-button" title="Upload files" @click="fileInput?.click()">
                        <i class="pi pi-upload"></i>
                    </button>
                    <button
                        class="object-button"
                        title="Upload directory"
                        @click="directoryInput?.click()"
                    >
                        <i class="pi pi-folder-open"></i>
                    </button>
                    <button class="object-button" title="New directory" @click="showCreateModal = true">
                        <i class="pi pi-plus"></i>
                    </button>
                    <button class="object-button" title="Refresh" @click="fetchDirectory">
                        <i class="pi pi-refresh"></i>
                    </button>
                </div>
                <input ref="fileInput" type="file" multiple hidden @change="onFilesSelected" />
                <input
                    ref="directoryInput"
                    type="file"
                    webkitdirectory
                    hidden
                    @change="onFilesSelected"
                />
            </div>

            <ObjectUploadPanel
                v-if="uploads.length > 0"
                :uploads="uploads"
                @abort="abortUploads"
            />

            <table class="overview-table" v-if="entries.length > 0">
                <thead>
                    <tr>
                        <th>Name</th>
                        <th>Size</th>
                        <th>Type</th>
                        <th>Modified</th>
                        <th>Public</th>
                        <th>Actions</th>
                    </tr>
                </thead>
                <tbody>
                    <tr
                        v-for="entry in entries"
                        :key="entry.uuid"
                        :class="{ 'object-directory': entry.is_directory }"
                        @dblclick="entry.is_directory && openDirectory(entry.path)"
                    >
                        <td>
                            <i :class="['pi', entry.is_directory ? 'pi-folder' : 'pi-file']"></i>
                            {{ entry.name }}
                        </td>
                        <td>{{ entry.is_directory ? "" : common.formatFileSize(entry.file_size) }}</td>
                        <td>{{ entry.content_type }}</td>
                        <td>{{ common.formatDateTime(entry.updated_at) }}</td>
                        <td>
                            <span
                                v-if="entry.public_url"
                                class="object-public-badge"
                                :title="entry.is_public ? 'public' : 'public by its directory'"
                            >
                                {{ entry.is_public ? "public" : "inherited" }}
                            </span>
                        </td>
                        <td>
                            <div class="table-dropdown" @click.stop="toggleDropdown(entry.uuid)">
                                ⋮
                                <div v-if="openDropdown === entry.uuid" class="table-dropdown-menu">
                                    <button v-if="entry.is_directory" @click="openDirectory(entry.path)">
                                        Open
                                    </button>
                                    <button v-else @click="download(entry)">Download</button>
                                    <button @click="openModal('move', entry)">Move / Rename</button>
                                    <button @click="openModal('public', entry)">Public access</button>
                                    <button @click="openModal('delete', entry)">Delete</button>
                                </div>
                            </div>
                        </td>
                    </tr>
                </tbody>
            </table>

            <NoEntries v-else text="No files found, drop files or directories here to upload them" />
        </div>

        <ObjectDirectoryCreateModal
            v-if="showCreateModal"
            :directory="currentPath"
            :icons="icons"
            @accept="acceptModal"
            @cancel="closeModals"
        />
        <ObjectMoveModal
            v-if="modal === 'move' && selected"
            :entry="selected"
            :icons="icons"
            @accept="acceptModal"
            @cancel="closeModals"
        />
        <ObjectPublicModal
            v-if="modal === 'public' && selected"
            :entry="selected"
            :icons="icons"
            @changed="fetchDirectory"
            @cancel="closeModals"
        />
        <ObjectDeleteModal
            v-if="modal === 'delete' && selected"
            :entry="selected"
            :icons="icons"
            @accept="acceptModal"
            @cancel="closeModals"
        />
    </div>
    <div v-if="errorPopupMsg" class="error-popup">
        <button class="error-close-btn" @click="errorPopupMsg = ''">✕</button>
        {{ errorPopupMsg }}
    </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted, onBeforeUnmount, inject } from "vue";
import axios from "axios";

import { ryokan } from "@/api";
import type { ObjectBasicResp } from "@/api";
import common from "@/common";
import { handleAxiosError } from "@/handleAxiosError";
import NoEntries from "@/components/no_entries.vue";
import ObjectUploadPanel from "./object_upload_panel.vue";
import type { UploadItem } from "./object_upload_panel.vue";
import ObjectDirectoryCreateModal from "./object_directory_create_modal.vue";
import ObjectMoveModal from "./object_move_modal.vue";
import ObjectPublicModal from "./object_public_modal.vue";
import ObjectDeleteModal from "./object_delete_modal.vue";
import { breadcrumb, childPath } from "./object_path";

/** Maximum number of files, which are uploaded at the same time */
const MAX_PARALLEL_UPLOADS = 3;

const icons = inject<{ acceptIcon: string; cancelIcon: string }>("icons")!;
const errorPopupMsg = ref<string>("");
const currentPath = ref("/");
const entries = ref<ObjectBasicResp[]>([]);
const crumbs = computed(() => breadcrumb(currentPath.value));
const fileInput = ref<HTMLInputElement | null>(null);
const directoryInput = ref<HTMLInputElement | null>(null);
const overwrite = ref(false);
const dragging = ref(false);

async function fetchDirectory() {
    try {
        const directory = await ryokan.getObject(currentPath.value);
        entries.value = directory.entries;
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to load directory");
    }
}

async function openDirectory(path: string) {
    openDropdown.value = null;
    currentPath.value = path;
    await fetchDirectory();
}

//=============================================================================
// Download
//=============================================================================
async function download(entry: ObjectBasicResp) {
    openDropdown.value = null;
    try {
        // the files are limited by the maximum file-size of ryokan, so they fit into memory
        const blob = await ryokan.downloadObjectFile(entry.path);
        const url = URL.createObjectURL(blob);
        const link = document.createElement("a");
        link.href = url;
        link.download = entry.name;
        link.click();
        URL.revokeObjectURL(url);
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to download file");
    }
}

//=============================================================================
// Uploads
//=============================================================================
const uploads = ref<UploadItem[]>([]);
let abortController: AbortController | null = null;

/**
 * Adds files to the uploads and starts them. The relative path of every file is appended to the
 * current directory, so a directory is uploaded with its structure.
 *
 * @param files - The files together with their path relative to the current directory
 */
async function startUploads(files: { relativePath: string; file: File }[]) {
    const targetDirectory = currentPath.value;
    const items: UploadItem[] = files.map(({ relativePath, file }) => ({
        path: childPath(targetDirectory, relativePath),
        file,
        loaded: 0,
        state: "queued",
        error: "",
    }));
    uploads.value.push(...items);
    abortController ??= new AbortController();
    const signal = abortController.signal;

    // a fixed number of workers takes the files one by one from the queue. The queue holds the
    // reactive entries of the list, so the panel shows their progress.
    const queue = uploads.value.slice(-items.length);
    const worker = async () => {
        for (let current = queue.shift(); current; current = queue.shift()) {
            if (signal.aborted) {
                current.state = "aborted";
                continue;
            }
            current.state = "running";
            try {
                await ryokan.uploadObjectFile(current.path, current.file, overwrite.value, {
                    onProgress: (loaded) => (current.loaded = loaded),
                    signal,
                });
                current.loaded = current.file.size;
                current.state = "done";
            } catch (err) {
                if (axios.isCancel(err)) {
                    current.state = "aborted";
                } else {
                    current.state = "error";
                    current.error = handleAxiosError(err, "Upload failed");
                }
            }
        }
    };
    const workers = Array.from({ length: Math.min(MAX_PARALLEL_UPLOADS, items.length) }, worker);
    await Promise.all(workers);
    finishUploads();
    await fetchDirectory();
}

/**
 * Hides the progress, when all uploads are finished. Uploads, which were started in the meantime,
 * keep it visible. The failed files are shown as error, because the panel is gone afterwards.
 */
function finishUploads() {
    const running = uploads.value.some(
        (upload) => upload.state === "queued" || upload.state === "running",
    );
    if (running) return;

    const failed = uploads.value.filter((upload) => upload.state === "error");
    if (failed.length > 0) {
        errorPopupMsg.value = `Failed to upload ${failed.length} of ${uploads.value.length} files: `
            + failed.map((upload) => `${upload.path} (${upload.error})`).join(", ");
    }
    uploads.value = [];
}

function abortUploads() {
    abortController?.abort();
    abortController = null;
}

function onFilesSelected(event: Event) {
    const input = event.target as HTMLInputElement;
    const files = Array.from(input.files ?? []).map((file) => ({
        // a directory-upload has the relative path within the selected directory
        relativePath: file.webkitRelativePath || file.name,
        file,
    }));
    input.value = "";
    if (files.length > 0) {
        startUploads(files);
    }
}

/**
 * Reads all files of a dropped entry, directories recursively.
 *
 * @param entry - Dropped file or directory
 * @param prefix - Relative path of the directory of the entry
 *
 * @returns The files together with their relative paths
 */
async function readEntry(
    entry: FileSystemEntry,
    prefix: string,
): Promise<{ relativePath: string; file: File }[]> {
    const relativePath = prefix ? `${prefix}/${entry.name}` : entry.name;
    if (entry.isFile) {
        const file = await new Promise<File>((resolve, reject) =>
            (entry as FileSystemFileEntry).file(resolve, reject),
        );
        return [{ relativePath, file }];
    }
    const reader = (entry as FileSystemDirectoryEntry).createReader();
    const children: FileSystemEntry[] = [];
    // readEntries returns the entries in batches, until an empty batch is returned
    for (;;) {
        const batch = await new Promise<FileSystemEntry[]>((resolve, reject) =>
            reader.readEntries(resolve, reject),
        );
        if (batch.length === 0) break;
        children.push(...batch);
    }
    const files = await Promise.all(children.map((child) => readEntry(child, relativePath)));
    return files.flat();
}

async function handleDrop(event: DragEvent) {
    dragging.value = false;
    const items = Array.from(event.dataTransfer?.items ?? []);
    const dropped = items
        .map((item) => item.webkitGetAsEntry())
        .filter((entry): entry is FileSystemEntry => entry !== null);
    try {
        const files = (await Promise.all(dropped.map((entry) => readEntry(entry, "")))).flat();
        if (files.length > 0) {
            startUploads(files);
        }
    } catch (err) {
        errorPopupMsg.value = handleAxiosError(err, "Failed to read the dropped files");
    }
}

//=============================================================================
// Dropdown and modals
//=============================================================================
const openDropdown = ref<string | null>(null);
const modal = ref<"move" | "public" | "delete" | null>(null);
const selected = ref<ObjectBasicResp | null>(null);
const showCreateModal = ref(false);

function toggleDropdown(uuid: string) {
    openDropdown.value = openDropdown.value === uuid ? null : uuid;
}

function openModal(kind: "move" | "public" | "delete", entry: ObjectBasicResp) {
    selected.value = entry;
    modal.value = kind;
    openDropdown.value = null;
}

function closeModals() {
    modal.value = null;
    selected.value = null;
    showCreateModal.value = false;
    fetchDirectory();
}

async function acceptModal() {
    closeModals();
}

function handleClickOutside(event: MouseEvent) {
    const dropdowns = document.querySelectorAll(".table-dropdown");
    const clickedInside = Array.from(dropdowns).some((dropdown) =>
        dropdown.contains(event.target as Node),
    );
    if (!clickedInside) {
        openDropdown.value = null;
    }
}

onMounted(() => {
    fetchDirectory();
    window.addEventListener("click", handleClickOutside);
});

onBeforeUnmount(() => {
    window.removeEventListener("click", handleClickOutside);
    abortUploads();
});
</script>

<style scoped>
.object-card.dragging {
    outline: 2px dashed currentColor;
}

.object-toolbar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 0.5rem;
}

.object-breadcrumb a {
    color: inherit;
}

.object-actions {
    display: flex;
    gap: 0.5rem;
    align-items: center;
}

.object-button {
    background: none;
    border: 1px solid currentColor;
    border-radius: 0.3rem;
    color: inherit;
    cursor: pointer;
    padding: 0.3rem 0.5rem;
}

.object-directory {
    cursor: pointer;
}

.object-public-badge {
    border: 1px solid currentColor;
    border-radius: 0.5rem;
    font-size: 0.8rem;
    padding: 0 0.4rem;
}
</style>
