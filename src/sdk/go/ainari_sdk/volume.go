// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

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
