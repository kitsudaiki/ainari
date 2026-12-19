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

// CreateVolume creates a new, empty volume with the given size in GiB, which can be attached by
// every sakura-host as disk of a virtual machine.
func CreateVolume(context AccessContext, name string, size int) (map[string]interface{}, error) {
	path := "v1alpha/volume"
	jsonBody := map[string]interface{}{
		"name": name,
		"size": size,
	}
	return SendPost(context, context.RyokanAddress, path, jsonBody)
}

func GetVolume(context AccessContext, volumeUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/volume/%s", volumeUuid)
	vars := map[string]interface{}{}
	return SendGet(context, context.RyokanAddress, path, vars)
}

func ListVolume(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/volume"
	vars := map[string]interface{}{}
	return SendGet(context, context.RyokanAddress, path, vars)
}

// ResizeVolume grows a volume, which is not used by a virtual machine, to the new size in GiB.
func ResizeVolume(context AccessContext, volumeUuid string, size int) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/volume/%s/size", volumeUuid)
	jsonBody := map[string]interface{}{
		"size": size,
	}
	return SendPut(context, context.RyokanAddress, path, jsonBody)
}

// DeleteVolume deletes a volume, which is not used by a virtual machine.
func DeleteVolume(context AccessContext, volumeUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/volume/%s", volumeUuid)
	vars := map[string]interface{}{}
	return SendDelete(context, context.RyokanAddress, path, vars)
}

// GetVolumeCount returns the number of volumes of the user.
func GetVolumeCount(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/volume/count"
	vars := map[string]interface{}{}
	return SendGet(context, context.RyokanAddress, path, vars)
}
