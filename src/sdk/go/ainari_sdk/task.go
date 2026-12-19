/**
 * @author      Tobias Anker <tobias.anker@kitsunemimi.moe>
 *
 * @copyright   Apache License Version 2.0
 *
 *      Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
 *
 *      Licensed under the Apache License, Version 2.0 (the "License");
 *      you may not use this file except in compliance with the License.
 *      You may obtain a copy of the License at
 *
 *          http://www.apache.org/licenses/LICENSE-2.0
 *
 *      Unless required by applicable law or agreed to in writing, software
 *      distributed under the License is distributed on an "AS IS" BASIS,
 *      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 *      See the License for the specific language governing permissions and
 *      limitations under the License.
 */

package ainari_sdk

import (
	"fmt"
)

// CreateSnapshotSaveTask saves the root-disk of a virtual machine as new snapshot-image, or as new
// snapshot-volume, if the root-disk is a volume. The virtual machine is only paused during the
// copy, so data, which is still in its memory, is missing in the snapshot. Run `sync` inside the virtual machine right before creating the snapshot. With a
// secretUuid, the snapshot is encrypted with this already existing secret, instead of a new
// generated secret. An empty secretUuid generates a new secret.
func CreateSnapshotSaveTask(context AccessContext, toriiAddress string, name, virtual_machineUuid, secretUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/virtual_machine/%s/snapshot_save", virtual_machineUuid)
	jsonBody := map[string]interface{}{
		"name": name,
	}
	if secretUuid != "" {
		jsonBody["secret_uuid"] = secretUuid
	}
	return SendPost(context, toriiAddress, path, jsonBody)
}

// CreateSnapshotRestoreTask resets the root-disk of a virtual machine to an image, which must be a
// snapshot.
func CreateSnapshotRestoreTask(context AccessContext, toriiAddress string, virtual_machineUuid, imageUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/virtual_machine/%s/snapshot_restore", virtual_machineUuid)
	jsonBody := map[string]interface{}{
		"image_uuid": imageUuid,
	}
	return SendPost(context, toriiAddress, path, jsonBody)
}

// CreateSnapshotVolumeRestoreTask resets the volume of a virtual machine, whose root-disk is a
// volume, to a snapshot-volume of the same project.
func CreateSnapshotVolumeRestoreTask(context AccessContext, toriiAddress string, virtual_machineUuid, volumeUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/virtual_machine/%s/snapshot_restore", virtual_machineUuid)
	jsonBody := map[string]interface{}{
		"volume_uuid": volumeUuid,
	}
	return SendPost(context, toriiAddress, path, jsonBody)
}

// GetTask reads a single task. The tasks are not bound to a virtual machine anymore, but the
// torii-address of a virtual machine still selects the sakura-host, which holds the task.
func GetTask(context AccessContext, toriiAddress string, taskUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/task/%s", taskUuid)
	vars := map[string]interface{}{}
	return SendGet(context, toriiAddress, path, vars)
}

// ListTask lists all tasks of the sakura-host behind the given torii-address.
func ListTask(context AccessContext, toriiAddress string) (map[string]interface{}, error) {
	path := "v1alpha/task"
	vars := map[string]interface{}{}
	return SendGet(context, toriiAddress, path, vars)
}

func AbortTask(context AccessContext, toriiAddress string, taskUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/task/%s/abort", taskUuid)
	vars := map[string]interface{}{}
	return SendPut(context, toriiAddress, path, vars)
}
