// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

// Endpoints of the ryokan, mirroring `src/binaries/ryokan/src/api/routes/v1alpha.rs`.

import { ryokanClient } from "./client";
import type {
    HostBackupTargetUpdateReq,
    OnsenHostBasicResp,
    OnsenHostResp,
    ImageBasicResp,
    ImageResp,
    ImageType,
    ObjectResp,
    ObjectUsageResp,
    VolumeBasicResp,
    VolumeCreateReq,
    VolumeResizeReq,
    VolumeResp,
} from "./types";

//=============================================================================
// image
//=============================================================================

/** Options of an upload. */
export interface UploadOptions {
    /** Called while the files are sent, with the bytes already sent and the total bytes. */
    onProgress?: (loaded: number, total: number) => void;
    /** Aborts the upload, if the signal is triggered. */
    signal?: AbortSignal;
}

/**
 * `POST /v1alpha/image`
 *
 * Uploads a new image as multipart-form. The number of files depends on the type:
 * `disk` expects a single file. Type and size of the file are identified by ryokan.
 *
 * @param imageType - Type of the image, currently only `disk`
 * @param name - Name of the new image
 * @param files - Files to upload, in the order expected by the type
 * @param secretUuid - Optional existing secret to encrypt the image with. Without it, a new
 *                     secret is generated for the image.
 * @param options - Optional callback for the upload-progress and signal to abort the upload
 */
export async function createImage(
    imageType: ImageType,
    name: string,
    files: File[],
    secretUuid?: string,
    options: UploadOptions = {},
): Promise<ImageResp> {
    const formData = new FormData();
    formData.append("name", name);
    formData.append("image_type", imageType);
    if (secretUuid) {
        formData.append("secret_uuid", secretUuid);
    }
    files.forEach((file) => {
        formData.append("file", file);
    });

    const resp = await ryokanClient().post("/v1alpha/image", formData, {
        headers: { "Content-Type": "multipart/form-data" },
        signal: options.signal,
        onUploadProgress: (event) => {
            // the total is only unknown, if the browser can not determine the size of the body
            if (options.onProgress && event.total) {
                options.onProgress(event.loaded, event.total);
            }
        },
    });
    return resp.data;
}

/** `GET /v1alpha/image` */
export async function listImages(): Promise<ImageBasicResp[]> {
    const resp = await ryokanClient().get("/v1alpha/image");
    return resp.data.images;
}

/** `GET /v1alpha/image/{image_uuid}` */
export async function getImage(uuid: string): Promise<ImageResp> {
    const resp = await ryokanClient().get(`/v1alpha/image/${uuid}`);
    return resp.data;
}

/** `DELETE /v1alpha/image/{image_uuid}` */
export async function deleteImage(uuid: string): Promise<void> {
    await ryokanClient().delete(`/v1alpha/image/${uuid}`);
}

/** `GET /v1alpha/image/count` */
export async function getImageCount(): Promise<number> {
    const resp = await ryokanClient().get("/v1alpha/image/count");
    return resp.data.number_of_items;
}

//=============================================================================
// volume
//=============================================================================

/**
 * `POST /v1alpha/volume`
 *
 * Creates a new, empty volume, which is `AVAILABLE`, when it is returned.
 */
export async function createVolume(body: VolumeCreateReq): Promise<VolumeResp> {
    const resp = await ryokanClient().post("/v1alpha/volume", body);
    return resp.data;
}

/** `GET /v1alpha/volume` */
export async function listVolumes(): Promise<VolumeBasicResp[]> {
    const resp = await ryokanClient().get("/v1alpha/volume");
    return resp.data.volumes;
}

/** `GET /v1alpha/volume/{volume_uuid}` */
export async function getVolume(uuid: string): Promise<VolumeResp> {
    const resp = await ryokanClient().get(`/v1alpha/volume/${uuid}`);
    return resp.data;
}

/**
 * `PUT /v1alpha/volume/{volume_uuid}/size`
 *
 * Grows a volume, which is `AVAILABLE`. A volume never shrinks.
 */
export async function resizeVolume(uuid: string, body: VolumeResizeReq): Promise<VolumeResp> {
    const resp = await ryokanClient().put(`/v1alpha/volume/${uuid}/size`, body);
    return resp.data;
}

/** `DELETE /v1alpha/volume/{volume_uuid}` */
export async function deleteVolume(uuid: string): Promise<void> {
    await ryokanClient().delete(`/v1alpha/volume/${uuid}`);
}

/** `GET /v1alpha/volume/count` */
export async function getVolumeCount(): Promise<number> {
    const resp = await ryokanClient().get("/v1alpha/volume/count");
    return resp.data.number_of_items;
}

//=============================================================================
// onsen-host
//=============================================================================

/** `GET /v1alpha/host/admin` */
export async function listOnsenHosts(): Promise<OnsenHostBasicResp[]> {
    const resp = await ryokanClient().get("/v1alpha/host/admin");
    return resp.data.hosts;
}

/** `GET /v1alpha/host/{host_uuid}/admin` */
export async function getOnsenHost(uuid: string): Promise<OnsenHostResp> {
    const resp = await ryokanClient().get(`/v1alpha/host/${uuid}/admin`);
    return resp.data;
}

/**
 * `PUT /v1alpha/host/{host_uuid}/backup_target/admin`
 *
 * A backup-target only stores the backups of isekai. It can only be marked, while it stores no
 * images or snapshots, and only be unmarked, while it stores no backups.
 */
export async function setOnsenHostBackupTarget(
    uuid: string,
    body: HostBackupTargetUpdateReq,
): Promise<OnsenHostResp> {
    const resp = await ryokanClient().put(`/v1alpha/host/${uuid}/backup_target/admin`, body);
    return resp.data;
}

/** `DELETE /v1alpha/host/{host_uuid}/admin` */
export async function deleteOnsenHost(uuid: string): Promise<void> {
    await ryokanClient().delete(`/v1alpha/host/${uuid}/admin`);
}

//=============================================================================
// object store
//=============================================================================

/** `GET /v1alpha/object?path=`: file or directory with its direct entries. */
export async function getObject(path: string): Promise<ObjectResp> {
    const resp = await ryokanClient().get("/v1alpha/object", { params: { path } });
    return resp.data;
}

/** `POST /v1alpha/object/directory`: creates a directory together with its missing parents. */
export async function createObjectDirectory(path: string): Promise<ObjectResp> {
    const resp = await ryokanClient().post("/v1alpha/object/directory", { path });
    return resp.data;
}

/**
 * `POST /v1alpha/object/file`
 *
 * Uploads a file into the object store as multipart-form. Missing parent-directories are
 * created.
 *
 * @param path - Absolute path of the new file
 * @param file - Content of the file
 * @param overwrite - Replaces an existing file, otherwise an existing file is a conflict
 * @param options - Optional callback for the upload-progress and signal to abort the upload
 */
export async function uploadObjectFile(
    path: string,
    file: Blob,
    overwrite: boolean,
    options: UploadOptions = {},
): Promise<ObjectResp> {
    const formData = new FormData();
    formData.append("path", path);
    formData.append("overwrite", overwrite ? "true" : "false");
    formData.append("file", file);

    const resp = await ryokanClient().post("/v1alpha/object/file", formData, {
        headers: { "Content-Type": "multipart/form-data" },
        signal: options.signal,
        onUploadProgress: (event) => {
            if (options.onProgress && event.total) {
                options.onProgress(event.loaded, event.total);
            }
        },
    });
    return resp.data;
}

/** `GET /v1alpha/object/file?path=`: content of a file as blob. */
export async function downloadObjectFile(path: string): Promise<Blob> {
    const resp = await ryokanClient().get("/v1alpha/object/file", {
        params: { path },
        responseType: "blob",
    });
    return resp.data;
}

/** `POST /v1alpha/object/move`: moves and/or renames a file or directory. */
export async function moveObject(sourcePath: string, targetPath: string): Promise<ObjectResp> {
    const resp = await ryokanClient().post("/v1alpha/object/move", {
        source_path: sourcePath,
        target_path: targetPath,
    });
    return resp.data;
}

/** `DELETE /v1alpha/object?path=&recursive=`: deletes a file or a directory. */
export async function deleteObject(path: string, recursive: boolean): Promise<void> {
    await ryokanClient().delete("/v1alpha/object", { params: { path, recursive } });
}

/** `PUT /v1alpha/object/public`: enables or disables the public access of an entry. */
export async function setObjectPublic(path: string, isPublic: boolean): Promise<ObjectResp> {
    const resp = await ryokanClient().put("/v1alpha/object/public", {
        path,
        is_public: isPublic,
    });
    return resp.data;
}

/** `GET /v1alpha/object/usage`: usage of the object store, which counts to the quota. */
export async function getObjectUsage(): Promise<ObjectUsageResp> {
    const resp = await ryokanClient().get("/v1alpha/object/usage");
    return resp.data;
}
