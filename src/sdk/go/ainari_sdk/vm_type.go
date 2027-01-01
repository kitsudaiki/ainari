// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_sdk

import (
	"fmt"
)

// CreateVmType creates a new vm-type, which defines the number of cores, the amount of memory in
// MiB and the size of the local root-disk in GiB of a virtual machine. Only admins are allowed to
// do this.
func CreateVmType(context AccessContext, name string, numberOfCores int32, amountOfMemory int64, diskSize int64) (map[string]interface{}, error) {
	path := "v1alpha/vm_type/admin"
	jsonBody := map[string]interface{}{
		"name":             name,
		"number_of_cores":  numberOfCores,
		"amount_of_memory": amountOfMemory,
		"disk_size":        diskSize,
	}
	return SendPost(context, context.HanamiAddress, path, jsonBody)
}

// UpdateVmType updates the values of a vm-type. Only the values, which are not nil, are changed.
// Only admins are allowed to do this.
func UpdateVmType(context AccessContext, vmTypeUuid string, name *string, numberOfCores *int32, amountOfMemory *int64, diskSize *int64) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/vm_type/%s/admin", vmTypeUuid)
	jsonBody := map[string]interface{}{}
	if name != nil {
		jsonBody["name"] = *name
	}
	if numberOfCores != nil {
		jsonBody["number_of_cores"] = *numberOfCores
	}
	if amountOfMemory != nil {
		jsonBody["amount_of_memory"] = *amountOfMemory
	}
	if diskSize != nil {
		jsonBody["disk_size"] = *diskSize
	}
	return SendPut(context, context.HanamiAddress, path, jsonBody)
}

func GetVmType(context AccessContext, vmTypeUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/vm_type/%s", vmTypeUuid)
	vars := map[string]interface{}{}
	return SendGet(context, context.HanamiAddress, path, vars)
}

func ListVmType(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/vm_type"
	vars := map[string]interface{}{}
	return SendGet(context, context.HanamiAddress, path, vars)
}

// DeleteVmType deletes a vm-type. Only admins are allowed to do this.
func DeleteVmType(context AccessContext, vmTypeUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/vm_type/%s/admin", vmTypeUuid)
	vars := map[string]interface{}{}
	return SendDelete(context, context.HanamiAddress, path, vars)
}
