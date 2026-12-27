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

package ainari_resources

import (
	ainarictl_common "ainarictl/common"
	"fmt"
	"os"

	ainari_sdk "github.com/kitsudaiki/ainari"
	"github.com/spf13/cobra"
)

var (
	snapshotImageUuid  string
	snapshotVolumeUuid string
	snapshotSecretUuid string
)

// getToriiAddress returns the address of the proxy, over which the sakura-host of a virtual
// machine is reachable.
func getToriiAddress(context ainari_sdk.AccessContext, virtual_machineUuid string) string {

	virtual_machine_data, err := ainari_sdk.GetVirtualMachine(context, virtual_machineUuid)
	if err != nil {
		fmt.Println(err)
		os.Exit(1)
	}

	value, ok := virtual_machine_data["torii_address"]
	if !ok {
		fmt.Println("key 'torii_address' not found in virtual_machine-output")
		os.Exit(1)
	}

	toriiAddress, ok := value.(string)
	if !ok {
		fmt.Println("torii_address is not a string")
		os.Exit(1)
	}

	return toriiAddress
}

var createSnapshotSaveTaskCmd = &cobra.Command{
	Use:   "snapshot_create [-s SECRET_UUID] VIRTUAL_MACHINE_UUID SNAPSHOT_NAME",
	Short: "Create a new task to save the root-disk of a virtual_machine as new snapshot-image.",
	Long: `Create a new task to save the root-disk of a virtual_machine as new snapshot-image.

The virtual_machine is only paused, while its root-disk is copied. Data, which was written shortly
before, can still be in the memory of the virtual_machine and is then missing in the snapshot.
Run 'sync' inside the virtual_machine right before creating the snapshot.

With '-s SECRET_UUID', the snapshot is encrypted with this already existing secret, instead of a
new generated secret. This is not possible, if the root-disk is a volume.`,
	Args: cobra.ExactArgs(2),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		virtual_machineUuid := args[0]
		toriiAddress := getToriiAddress(context, virtual_machineUuid)
		snapshotName := args[1]
		content, err := ainari_sdk.CreateSnapshotSaveTask(context, toriiAddress, snapshotName, virtual_machineUuid, snapshotSecretUuid)
		if err == nil {
			ainarictl_common.PrintSingle(content)
		} else {
			fmt.Println(err)
			os.Exit(1)
		}
	},
}

var createSnapshotRestoreTaskCmd = &cobra.Command{
	Use:   "snapshot_restore (-i IMAGE_UUID | -v VOLUME_UUID) VIRTUAL_MACHINE_UUID",
	Short: "Create a new task to reset the root-disk of a virtual_machine to a snapshot.",
	Long: `Create a new task to reset the root-disk of a virtual_machine to a snapshot.

A local root-disk is reset with -i to an image, which is marked as snapshot. A root-disk, which is
a volume, is reset with -v to a snapshot-volume. The virtual_machine is shut down, while its
root-disk is replaced, and booted again afterwards.`,
	Args: cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		virtual_machineUuid := args[0]
		toriiAddress := getToriiAddress(context, virtual_machineUuid)
		var content map[string]interface{}
		if snapshotVolumeUuid != "" {
			content, err = ainari_sdk.CreateSnapshotVolumeRestoreTask(context, toriiAddress, virtual_machineUuid, snapshotVolumeUuid)
		} else {
			content, err = ainari_sdk.CreateSnapshotRestoreTask(context, toriiAddress, virtual_machineUuid, snapshotImageUuid)
		}
		if err == nil {
			ainarictl_common.PrintSingle(content)
		} else {
			fmt.Println(err)
			os.Exit(1)
		}
	},
}

var getTaskCmd = &cobra.Command{
	// the task itself is not bound to a virtual machine anymore, but the virtual machine is still
	// required here to address the sakura-host, which holds the task
	Use:   "get VIRTUAL_MACHINE_UUID TASK_UUID",
	Short: "Get information of a specific task of the sakura-host of a virtual machine.",
	Args:  cobra.ExactArgs(2),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		virtual_machineUuid := args[0]
		toriiAddress := getToriiAddress(context, virtual_machineUuid)
		taskUuid := args[1]
		content, err := ainari_sdk.GetTask(context, toriiAddress, taskUuid)
		if err == nil {
			ainarictl_common.PrintSingle(content)
		} else {
			fmt.Println(err)
			os.Exit(1)
		}
	},
}

var listTaskCmd = &cobra.Command{
	// the tasks are not listed per virtual machine anymore, but the virtual machine is still
	// required here to address the sakura-host, whose tasks are listed
	Use:   "list VIRTUAL_MACHINE_UUID",
	Short: "List all tasks of the sakura-host of a virtual machine.",
	Args:  cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		virtual_machineUuid := args[0]
		toriiAddress := getToriiAddress(context, virtual_machineUuid)
		content, err := ainari_sdk.ListTask(context, toriiAddress)
		if err == nil {
			ainarictl_common.PrintList(content["tasks"].([]interface{}))
		} else {
			fmt.Println(err)
			os.Exit(1)
		}
	},
}

var abortTaskCmd = &cobra.Command{
	// the task itself is not bound to a virtual machine anymore, but the virtual machine is still
	// required here to address the sakura-host, which holds the task
	Use:   "abort VIRTUAL_MACHINE_UUID TASK_UUID",
	Short: "Abort a specific task of the sakura-host of a virtual machine.",
	Args:  cobra.ExactArgs(2),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		virtual_machineUuid := args[0]
		toriiAddress := getToriiAddress(context, virtual_machineUuid)
		taskUuid := args[1]
		content, err := ainari_sdk.AbortTask(context, toriiAddress, taskUuid)
		if err == nil {
			ainarictl_common.PrintSingle(content)
		} else {
			fmt.Println(err)
			os.Exit(1)
		}
	},
}

var taskCmd = &cobra.Command{
	Use:   "task",
	Short: "Manage task.",
}

var createTaskCmd = &cobra.Command{
	Use:   "create",
	Short: "Create new task.",
}

func Init_Task_Commands(rootCmd *cobra.Command) {
	rootCmd.AddCommand(taskCmd)

	taskCmd.AddCommand(createTaskCmd)

	createTaskCmd.AddCommand(createSnapshotSaveTaskCmd)
	createSnapshotSaveTaskCmd.Flags().StringVarP(&snapshotSecretUuid, "secret", "s", "", "UUID of an existing secret to encrypt the snapshot with, instead of a new generated secret (optional)")

	createTaskCmd.AddCommand(createSnapshotRestoreTaskCmd)
	createSnapshotRestoreTaskCmd.Flags().StringVarP(&snapshotImageUuid, "image_uuid", "i", "", "UUID of the image, which must be a snapshot, for a local root-disk")
	createSnapshotRestoreTaskCmd.Flags().StringVarP(&snapshotVolumeUuid, "volume_uuid", "v", "", "UUID of the snapshot-volume for a root-disk, which is a volume")
	createSnapshotRestoreTaskCmd.MarkFlagsOneRequired("image_uuid", "volume_uuid")
	createSnapshotRestoreTaskCmd.MarkFlagsMutuallyExclusive("image_uuid", "volume_uuid")

	taskCmd.AddCommand(getTaskCmd)

	taskCmd.AddCommand(listTaskCmd)

	taskCmd.AddCommand(abortTaskCmd)
}
