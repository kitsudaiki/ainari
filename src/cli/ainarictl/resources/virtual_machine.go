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
	virtual_machineVmTypeUuid    string
	virtual_machineNetworkUuid   string
	virtual_machineImageUuid     string
	virtual_machinePublicKeyUuid string
	virtual_machineIsolatedHost  bool
	virtual_machineHostUuid      string
	virtual_machineTargetHost    string
	virtual_machineLiveMigration bool
	virtual_machineVolumeSize    int
	virtual_machineVolumeUuid    string
)

var createVirtualMachineCmd = &cobra.Command{
	Use:   "create -t VM_TYPE_UUID -u NETWORK_UUID [-i IMAGE_UUID] -k PUBLIC_KEY_UUID [--volume_size GIB | --volume VOLUME_UUID] [--isolated_host] [--host HOST_UUID] NAME",
	Short: "Create a new virtual machine.",
	Long: `Create a new virtual machine.

Without --volume_size and --volume, the root-disk is a local disk of the sakura-host with the
disk-size of the vm-type. With --volume_size, a new volume with this size in GiB is created as
root-disk, into which the image is installed. It is deleted again, if the virtual machine can't be
created. With --volume, an existing volume is the root-disk: a new volume needs an image, a volume,
which was already used, needs none, because the virtual machine boots from its content.`,
	Args: cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		virtual_machineName := args[0]

		// reserve the virtual machine on one of the sakura-hosts, create it there and remove an own
		// volume again, if this fails
		content, err := ainari_sdk.CreateFullVirtualMachine(context, ainari_sdk.VirtualMachineRequest{
			Name:          virtual_machineName,
			VmTypeUuid:    virtual_machineVmTypeUuid,
			NetworkUuid:   virtual_machineNetworkUuid,
			ImageUuid:     virtual_machineImageUuid,
			PublicKeyUuid: virtual_machinePublicKeyUuid,
			IsolatedHost:  virtual_machineIsolatedHost,
			HostUuid:      virtual_machineHostUuid,
			VolumeSize:    virtual_machineVolumeSize,
			VolumeUuid:    virtual_machineVolumeUuid,
		})
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		virtual_machineUuid, _ := getVirtualMachineAccess(content)

		// the output of the reservation doesn't contain the image yet, so the virtual machine is
		// requested again after the creation was started
		content, err = ainari_sdk.GetVirtualMachine(context, virtual_machineUuid)
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		ainarictl_common.PrintSingle(content)
	},
}

// getVirtualMachineAccess reads the uuid and the torii-address of a virtual machine from the
// output of the reserve-call, which are required to address the sakura-host of the virtual machine.
func getVirtualMachineAccess(virtual_machine_data map[string]interface{}) (string, string) {
	value, ok := virtual_machine_data["uuid"]
	if !ok {
		fmt.Println("key 'uuid' not found in virtual_machine-output")
		os.Exit(1)
	}
	virtual_machineUuid, ok := value.(string)
	if !ok {
		fmt.Println("uuid is not a string")
		os.Exit(1)
	}

	value, ok = virtual_machine_data["torii_address"]
	if !ok {
		fmt.Println("key 'torii_address' not found in virtual_machine-output")
		os.Exit(1)
	}
	toriiAddress, ok := value.(string)
	if !ok {
		fmt.Println("torii_address is not a string")
		os.Exit(1)
	}

	return virtual_machineUuid, toriiAddress
}

var getVirtualMachineCmd = &cobra.Command{
	Use:   "get VIRTUAL_MACHINE_UUID",
	Short: "Get information of a specific virtual machine.",
	Args:  cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		virtual_machineUuid := args[0]
		content, err := ainari_sdk.GetVirtualMachine(context, virtual_machineUuid)
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		ainarictl_common.PrintSingle(content)
	},
}

var listVirtualMachineCmd = &cobra.Command{
	Use:   "list",
	Short: "List all virtual machine.",
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		content, err := ainari_sdk.ListVirtualMachine(context)
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		ainarictl_common.PrintList(content["virtual_machines"].([]interface{}))
	},
}

var deleteVirtualMachineCmd = &cobra.Command{
	Use:   "delete VIRTUAL_MACHINE_UUID",
	Short: "Delete a specific virtual machine from the backend.",
	Args:  cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		virtual_machineUuid := args[0]
		_, err = ainari_sdk.DeleteVirtualMachine(context, virtual_machineUuid)
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		fmt.Printf("deletion of virtual machine '%v' started\n", virtual_machineUuid)
	},
}

// newVirtualMachinePowerCmd builds a command, which creates a task on the sakura-host of a virtual
// machine to change its power-state. The start-, stop- and reboot-commands only differ in the
// called sdk-function.
func newVirtualMachinePowerCmd(
	use string,
	short string,
	powerFunc func(ainari_sdk.AccessContext, string, string) (map[string]interface{}, error),
) *cobra.Command {
	return &cobra.Command{
		Use:   use + " VIRTUAL_MACHINE_UUID",
		Short: short,
		Args:  cobra.ExactArgs(1),
		Run: func(cmd *cobra.Command, args []string) {
			context, err := Login()
			if err != nil {
				fmt.Println(err)
				os.Exit(1)
			}
			virtual_machineUuid := args[0]
			toriiAddress := getToriiAddress(context, virtual_machineUuid)
			content, err := powerFunc(context, toriiAddress, virtual_machineUuid)
			if err != nil {
				fmt.Println(err)
				os.Exit(1)
			}
			ainarictl_common.PrintSingle(content)
		},
	}
}

var startVirtualMachineCmd = newVirtualMachinePowerCmd(
	"start",
	"Create a new task to boot a stopped virtual machine again.",
	ainari_sdk.StartVirtualMachine)

var stopVirtualMachineCmd = newVirtualMachinePowerCmd(
	"stop",
	"Create a new task to shut down a virtual machine, which keeps all of its resources.",
	ainari_sdk.StopVirtualMachine)

var rebootVirtualMachineCmd = newVirtualMachinePowerCmd(
	"reboot",
	"Create a new task to reboot a running virtual machine.",
	ainari_sdk.RebootVirtualMachine)

var migrateVirtualMachineCmd = &cobra.Command{
	Use:   "migrate -t TARGET_HOST_UUID [--live[=false]] VIRTUAL_MACHINE_UUID",
	Short: "Move a virtual machine to another sakura-host (admin only).",
	Long: `Move a virtual machine to another sakura-host. This can only be done by an admin.

A cold migration shuts the virtual machine down, transfers its local disk to the target host and
boots it there again, if it was running before. A running virtual machine with a volume is
migrated live without stopping it, which --live=false turns into a cold migration. --live is
rejected for a virtual machine with a local disk. It keeps its address, its proxy-address and its
packet-filters. The migration runs in the background: the virtual machine is in the state
MIGRATING, until it is running or stopped on the target host again. If the migration fails, the
virtual machine is started on its current host again.`,
	Args: cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		virtual_machineUuid := args[0]
		var live *bool
		if cmd.Flags().Changed("live") {
			live = &virtual_machineLiveMigration
		}
		content, err := ainari_sdk.MigrateVirtualMachine(context, virtual_machineUuid, virtual_machineTargetHost, live)
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		ainarictl_common.PrintSingle(content)
	},
}

var getVirtualMachineCountCmd = &cobra.Command{
	Use:   "count",
	Short: "Get the number of virtual machines of the project.",
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		content, err := ainari_sdk.GetVirtualMachineCount(context)
		if err == nil {
			ainarictl_common.PrintSingle(content)
		} else {
			fmt.Println(err)
			os.Exit(1)
		}
	},
}

var virtual_machineCmd = &cobra.Command{
	Use:   "vm",
	Short: "Manage virtual machines.",
}

func Init_VirtualMachine_Commands(rootCmd *cobra.Command) {
	rootCmd.AddCommand(virtual_machineCmd)

	virtual_machineCmd.AddCommand(createVirtualMachineCmd)
	createVirtualMachineCmd.Flags().StringVarP(&virtual_machineVmTypeUuid, "vm_type", "t", "", "UUID of the vm-type, which defines the cores, memory and disk-size of the virtual machine (mandatory)")
	createVirtualMachineCmd.Flags().StringVarP(&virtual_machineNetworkUuid, "network", "u", "", "UUID of the network of the virtual machine (mandatory)")
	createVirtualMachineCmd.Flags().StringVarP(&virtual_machineImageUuid, "image", "i", "", "UUID of the image of the virtual machine (mandatory, except for a volume, which was already used)")
	createVirtualMachineCmd.Flags().StringVarP(&virtual_machinePublicKeyUuid, "public_key", "k", "", "UUID of the public-key, which is deployed in the virtual machine (mandatory)")
	createVirtualMachineCmd.Flags().BoolVar(&virtual_machineIsolatedHost, "isolated_host", false, "Place the virtual machine only on a host, which is isolated for the project")
	createVirtualMachineCmd.Flags().StringVar(&virtual_machineHostUuid, "host", "", "UUID of the sakura-host, which runs the virtual machine (admin only, fails without enough free resources on it)")
	createVirtualMachineCmd.Flags().IntVar(&virtual_machineVolumeSize, "volume_size", 0, "Size in GiB of a new volume, which is the root-disk of the virtual machine")
	createVirtualMachineCmd.Flags().StringVar(&virtual_machineVolumeUuid, "volume", "", "UUID of an existing volume, which is the root-disk of the virtual machine")
	createVirtualMachineCmd.MarkFlagsMutuallyExclusive("volume_size", "volume")
	cobra.CheckErr(createVirtualMachineCmd.MarkFlagRequired("vm_type"))
	cobra.CheckErr(createVirtualMachineCmd.MarkFlagRequired("network"))
	cobra.CheckErr(createVirtualMachineCmd.MarkFlagRequired("public_key"))

	virtual_machineCmd.AddCommand(getVirtualMachineCmd)

	virtual_machineCmd.AddCommand(listVirtualMachineCmd)

	virtual_machineCmd.AddCommand(deleteVirtualMachineCmd)

	virtual_machineCmd.AddCommand(startVirtualMachineCmd)

	virtual_machineCmd.AddCommand(stopVirtualMachineCmd)

	virtual_machineCmd.AddCommand(rebootVirtualMachineCmd)

	virtual_machineCmd.AddCommand(getVirtualMachineCountCmd)

	virtual_machineCmd.AddCommand(migrateVirtualMachineCmd)
	migrateVirtualMachineCmd.Flags().StringVarP(&virtual_machineTargetHost, "target", "t", "", "UUID of the sakura-host, which runs the virtual machine afterwards (mandatory)")
	cobra.CheckErr(migrateVirtualMachineCmd.MarkFlagRequired("target"))
	migrateVirtualMachineCmd.Flags().BoolVar(&virtual_machineLiveMigration, "live", false, "Migrate a running virtual machine with a volume live (default), false forces a cold migration")
}
