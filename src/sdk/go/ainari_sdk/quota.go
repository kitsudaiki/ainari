// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_sdk

import (
	"fmt"
)

// GetOwnQuota returns the quota of the project, for which the token of the access-context was created.
func GetOwnQuota(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/quota"
	vars := map[string]interface{}{}
	return SendGet(context, context.MikoAddress, path, vars)
}

// GetQuota returns the quota of the given project. Only admins are allowed to do this.
func GetQuota(context AccessContext, projectId string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/quota/%s/admin", projectId)
	vars := map[string]interface{}{}
	return SendGet(context, context.MikoAddress, path, vars)
}

func ListQuota(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/quota/admin"
	vars := map[string]interface{}{}
	return SendGet(context, context.MikoAddress, path, vars)
}

// SetQuota sets new limits for the given project. Only admins are allowed to do this.
func SetQuota(context AccessContext, projectId string, maxVirtualMachine, maxImage, maxSecret, maxNetwork, maxFloatingIp, maxVolume, maxVolumeSize, maxObject, maxObjectSize int) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/quota/%s/admin", projectId)
	jsonBody := map[string]interface{}{
		"max_virtual_machine": maxVirtualMachine,
		"max_image":           maxImage,
		"max_secret":          maxSecret,
		"max_network":         maxNetwork,
		"max_floating_ip":     maxFloatingIp,
		"max_volume":          maxVolume,
		"max_volume_size":     maxVolumeSize,
		"max_object":          maxObject,
		"max_object_size":     maxObjectSize,
	}
	return SendPut(context, context.MikoAddress, path, jsonBody)
}
