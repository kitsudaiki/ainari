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

// ReserveVirtualMachine reserves a new virtual machine on one of the sakura-hosts. The image and
// the public-key are not deployed here, but by the task of CreateVirtualMachine. The number of
// cores, the memory and the size of the local root-disk are taken from the vm-type. With
// isolatedHost, the virtual machine is only placed on a host, which is isolated for the project
// of the user. With hostUuid, an admin places the virtual machine on this specific sakura-host,
// which fails, if the host has not enough free resources. An empty hostUuid lets hanami select
// the host. diskType is "LOCAL" for a local root-disk with the disk-size of the vm-type or
// "VOLUME" for a volume, which is given to CreateVirtualMachine. An empty diskType is "LOCAL".
func ReserveVirtualMachine(context AccessContext, name string, vmTypeUuid string, networkUuid string, isolatedHost bool, hostUuid string, diskType string) (map[string]interface{}, error) {
	path := "v1alpha/virtual_machine"
	jsonBody := map[string]interface{}{
		"vm_type_uuid":  vmTypeUuid,
		"name":          name,
		"network_uuid":  networkUuid,
		"isolated_host": isolatedHost,
	}
	if hostUuid != "" {
		jsonBody["host_uuid"] = hostUuid
	}
	if diskType != "" {
		jsonBody["disk_type"] = diskType
	}
	return SendPost(context, context.HanamiAddress, path, jsonBody)
}

// MigrateVirtualMachine moves a virtual machine to another sakura-host, which is only allowed for
// admins. The migration runs in the background, so the call returns, as soon as it was accepted,
// with the uuids of the virtual machine and of its current and its new host. The virtual machine
// is in the state MIGRATING, while it is moved. With live set to true, a running virtual machine
// with a volume is moved without stopping it, false forces a cold migration and nil lets hanami
// decide (live for a running virtual machine with a volume, otherwise cold).
func MigrateVirtualMachine(context AccessContext, virtual_machineUuid string, targetHostUuid string, live *bool) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/virtual_machine/%s/migrate/admin", virtual_machineUuid)
	jsonBody := map[string]interface{}{
		"target_host_uuid": targetHostUuid,
	}
	if live != nil {
		jsonBody["live"] = *live
	}
	return SendPost(context, context.HanamiAddress, path, jsonBody)
}

// CreateVirtualMachine creates a task on the sakura-host of a reserved virtual machine, which
// installs the image and the public-key in the virtual machine and boots it.
func CreateVirtualMachine(context AccessContext, toriiAddress string, virtual_machineUuid, imageUuid, publicKeyUuid, volumeUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/virtual_machine/%s", virtual_machineUuid)
	jsonBody := map[string]interface{}{
		"vm_uuid":         virtual_machineUuid,
		"public_key_uuid": publicKeyUuid,
	}
	// a volume, which was already used, has no image, because it already contains the system
	if imageUuid != "" {
		jsonBody["image_uuid"] = imageUuid
	}
	if volumeUuid != "" {
		jsonBody["volume_uuid"] = volumeUuid
	}
	return SendPost(context, toriiAddress, path, jsonBody)
}

// VirtualMachineRequest contains the values of a new virtual machine for CreateFullVirtualMachine.
type VirtualMachineRequest struct {
	Name          string
	VmTypeUuid    string
	NetworkUuid   string
	ImageUuid     string
	PublicKeyUuid string
	IsolatedHost  bool
	HostUuid      string
	// VolumeSize creates a new volume with this size in GiB as root-disk, into which the image
	// is installed
	VolumeSize int
	// VolumeUuid uses this existing volume as root-disk. A volume, which was already used, needs
	// no image
	VolumeUuid string
}

// CreateFullVirtualMachine reserves a virtual machine and creates it on its sakura-host. Without
// VolumeSize and VolumeUuid, the root-disk is a local disk with the size of the vm-type. With
// VolumeSize, a new volume is created first, which is deleted again, if the virtual machine can
// not be reserved or created. An existing volume of VolumeUuid is never deleted. It returns the
// reserved virtual machine.
func CreateFullVirtualMachine(context AccessContext, request VirtualMachineRequest) (map[string]interface{}, error) {
	if request.VolumeSize > 0 && request.VolumeUuid != "" {
		return nil, fmt.Errorf("a virtual machine can't get a new and an existing volume")
	}

	diskType := "LOCAL"
	volumeUuid := request.VolumeUuid
	ownVolume := false
	if request.VolumeSize > 0 {
		volume, err := CreateVolume(context, request.Name+"-root", request.VolumeSize)
		if err != nil {
			return nil, err
		}
		uuid, ok := volume["uuid"].(string)
		if !ok {
			return nil, fmt.Errorf("the created volume has no uuid")
		}
		volumeUuid = uuid
		ownVolume = true
	}
	if volumeUuid != "" {
		diskType = "VOLUME"
	}

	// removes an own volume again, so a failed creation leaves nothing behind
	cleanup := func(virtual_machineUuid string) {
		if virtual_machineUuid != "" {
			_, _ = DeleteVirtualMachine(context, virtual_machineUuid)
		}
		if ownVolume {
			_, _ = DeleteVolume(context, volumeUuid)
		}
	}

	reserved, err := ReserveVirtualMachine(context, request.Name, request.VmTypeUuid, request.NetworkUuid, request.IsolatedHost, request.HostUuid, diskType)
	if err != nil {
		cleanup("")
		return nil, err
	}
	virtual_machineUuid, _ := reserved["uuid"].(string)
	toriiAddress, _ := reserved["torii_address"].(string)

	if _, err := CreateVirtualMachine(context, toriiAddress, virtual_machineUuid, request.ImageUuid, request.PublicKeyUuid, volumeUuid); err != nil {
		cleanup(virtual_machineUuid)
		return nil, err
	}
	return reserved, nil
}

// StartVirtualMachine creates a task on the sakura-host of a virtual machine, which boots the
// stopped virtual machine again.
func StartVirtualMachine(context AccessContext, toriiAddress string, virtual_machineUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/virtual_machine/%s/start", virtual_machineUuid)
	jsonBody := map[string]interface{}{}
	return SendPost(context, toriiAddress, path, jsonBody)
}

// StopVirtualMachine creates a task on the sakura-host of a virtual machine, which shuts down the
// virtual machine. It keeps all of its resources, so it can be started again later.
func StopVirtualMachine(context AccessContext, toriiAddress string, virtual_machineUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/virtual_machine/%s/stop", virtual_machineUuid)
	jsonBody := map[string]interface{}{}
	return SendPost(context, toriiAddress, path, jsonBody)
}

// RebootVirtualMachine creates a task on the sakura-host of a virtual machine, which reboots the
// running virtual machine.
func RebootVirtualMachine(context AccessContext, toriiAddress string, virtual_machineUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/virtual_machine/%s/reboot", virtual_machineUuid)
	jsonBody := map[string]interface{}{}
	return SendPost(context, toriiAddress, path, jsonBody)
}

func GetVirtualMachine(context AccessContext, virtual_machineUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/virtual_machine/%s", virtual_machineUuid)
	vars := map[string]interface{}{}
	return SendGet(context, context.HanamiAddress, path, vars)
}

func ListVirtualMachine(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/virtual_machine"
	vars := map[string]interface{}{}
	return SendGet(context, context.HanamiAddress, path, vars)
}

func DeleteVirtualMachine(context AccessContext, virtual_machineUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/virtual_machine/%s", virtual_machineUuid)
	vars := map[string]interface{}{}
	return SendDelete(context, context.HanamiAddress, path, vars)
}

// GetVirtualMachineCount returns the number of virtual machines of the project.
func GetVirtualMachineCount(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/virtual_machine/count"
	vars := map[string]interface{}{}
	return SendGet(context, context.HanamiAddress, path, vars)
}
