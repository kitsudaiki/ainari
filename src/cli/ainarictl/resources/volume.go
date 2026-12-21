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
	volumeSize int
)

var createVolumeCmd = &cobra.Command{
	Use:   "create -s SIZE NAME",
	Short: "Create a new, empty volume.",
	Long: `Create a new, empty volume with the given size in GiB.

The volume can be attached by every sakura-host as disk of a virtual machine and is always
encrypted by the sakura-host, which attaches it.`,
	Args: cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		volumeName := args[0]
		content, err := ainari_sdk.CreateVolume(context, volumeName, volumeSize)
		if err == nil {
			ainarictl_common.PrintSingle(content)
		} else {
			fmt.Println(err)
			os.Exit(1)
		}
	},
}

var getVolumeCmd = &cobra.Command{
	Use:   "get VOLUME_UUID",
	Short: "Get information of a specific volume.",
	Args:  cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		volumeUuid := args[0]
		content, err := ainari_sdk.GetVolume(context, volumeUuid)
		if err == nil {
			ainarictl_common.PrintSingle(content)
		} else {
			fmt.Println(err)
			os.Exit(1)
		}
	},
}

var listVolumeCmd = &cobra.Command{
	Use:   "list",
	Short: "List all volumes.",
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		content, err := ainari_sdk.ListVolume(context)
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		ainarictl_common.PrintList(content["volumes"].([]interface{}))
	},
}

var resizeVolumeCmd = &cobra.Command{
	Use:   "resize -s SIZE VOLUME_UUID",
	Short: "Grow a volume to a new size.",
	Long: `Grow a volume to the new size in GiB.

A volume can only grow and only while it is not used by a virtual machine. The file-system within
the volume has to be grown within the virtual machine afterwards.`,
	Args: cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		volumeUuid := args[0]
		content, err := ainari_sdk.ResizeVolume(context, volumeUuid, volumeSize)
		if err == nil {
			ainarictl_common.PrintSingle(content)
		} else {
			fmt.Println(err)
			os.Exit(1)
		}
	},
}

var deleteVolumeCmd = &cobra.Command{
	Use:   "delete VOLUME_UUID",
	Short: "Delete a specific volume, which is not used by a virtual machine.",
	Args:  cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		volumeUuid := args[0]
		_, err = ainari_sdk.DeleteVolume(context, volumeUuid)
		if err == nil {
			fmt.Printf("successfully deleted volume '%v'\n", volumeUuid)
		} else {
			fmt.Println(err)
			os.Exit(1)
		}
	},
}

var volumeCmd = &cobra.Command{
	Use:   "volume",
	Short: "Manage volumes, which are attached as disks of virtual machines.",
}

func Init_Volume_Commands(rootCmd *cobra.Command) {
	rootCmd.AddCommand(volumeCmd)

	volumeCmd.AddCommand(createVolumeCmd)
	createVolumeCmd.Flags().IntVarP(&volumeSize, "size", "s", 0, "Size of the volume in GiB (mandatory)")
	cobra.CheckErr(createVolumeCmd.MarkFlagRequired("size"))

	volumeCmd.AddCommand(getVolumeCmd)

	volumeCmd.AddCommand(listVolumeCmd)

	volumeCmd.AddCommand(resizeVolumeCmd)
	resizeVolumeCmd.Flags().IntVarP(&volumeSize, "size", "s", 0, "New size of the volume in GiB (mandatory)")
	cobra.CheckErr(resizeVolumeCmd.MarkFlagRequired("size"))

	volumeCmd.AddCommand(deleteVolumeCmd)
}
