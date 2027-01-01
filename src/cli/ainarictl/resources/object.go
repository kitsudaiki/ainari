// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_resources

import (
	ainarictl_common "ainarictl/common"
	"fmt"
	"os"

	ainari_sdk "github.com/kitsudaiki/ainari"
	"github.com/spf13/cobra"
)

var (
	objectRecursive bool
	objectOverwrite bool
	objectEnable    bool
	objectDisable   bool
)

var listObjectCmd = &cobra.Command{
	Use:   "list [PATH]",
	Short: "List the entries of a directory of the object store, the root without PATH.",
	Args:  cobra.MaximumNArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		exitOnError(err)
		path := "/"
		if len(args) == 1 {
			path = args[0]
		}
		content, err := ainari_sdk.GetObject(context, path)
		exitOnError(err)
		if entries, ok := content["entries"].([]interface{}); ok && content["is_directory"] == true {
			ainarictl_common.PrintList(entries)
		} else {
			ainarictl_common.PrintSingle(content)
		}
	},
}

var mkdirObjectCmd = &cobra.Command{
	Use:   "mkdir PATH",
	Short: "Create a directory in the object store together with its missing parents.",
	Args:  cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		exitOnError(err)
		content, err := ainari_sdk.CreateObjectDirectory(context, args[0])
		exitOnError(err)
		delete(content, "entries")
		ainarictl_common.PrintSingle(content)
	},
}

var uploadObjectCmd = &cobra.Command{
	Use:   "upload [-r] [--overwrite] LOCAL_PATH REMOTE_PATH",
	Short: "Upload a file, or with -r a directory, into the object store.",
	Long: `Upload a local file under REMOTE_PATH into the object store. Missing directories are
created. With -r the local directory is uploaded recursively into the directory REMOTE_PATH.
An existing file is only replaced with --overwrite.`,
	Args: cobra.ExactArgs(2),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		exitOnError(err)
		localPath, remotePath := args[0], args[1]

		if objectRecursive {
			count, err := ainari_sdk.UploadObjectDirectory(context, remotePath, localPath, objectOverwrite,
				func(path string) { fmt.Fprintf(os.Stderr, "uploading %s\n", path) })
			exitOnError(err)
			fmt.Printf("successfully uploaded %d files into '%s'\n", count, remotePath)
			return
		}

		bar := ainarictl_common.NewProgressBar("uploading")
		content, err := ainari_sdk.UploadObjectFile(context, remotePath, localPath, objectOverwrite,
			func(sent, total int64) { bar.Update(sent, total) })
		bar.Finish()
		exitOnError(err)
		delete(content, "entries")
		ainarictl_common.PrintSingle(content)
	},
}

var downloadObjectCmd = &cobra.Command{
	Use:   "download REMOTE_PATH LOCAL_PATH",
	Short: "Download a file of the object store into a local file.",
	Args:  cobra.ExactArgs(2),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		exitOnError(err)
		exitOnError(ainari_sdk.DownloadObjectFile(context, args[0], args[1]))
		fmt.Printf("successfully downloaded '%s' to '%s'\n", args[0], args[1])
	},
}

var moveObjectCmd = &cobra.Command{
	Use:   "move SOURCE_PATH TARGET_PATH",
	Short: "Move and/or rename a file or directory of the object store.",
	Args:  cobra.ExactArgs(2),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		exitOnError(err)
		content, err := ainari_sdk.MoveObject(context, args[0], args[1])
		exitOnError(err)
		delete(content, "entries")
		ainarictl_common.PrintSingle(content)
	},
}

var deleteObjectCmd = &cobra.Command{
	Use:   "delete [-r] PATH",
	Short: "Delete a file, or with -r a directory with its content, of the object store.",
	Args:  cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		exitOnError(err)
		_, err = ainari_sdk.DeleteObject(context, args[0], objectRecursive)
		exitOnError(err)
		fmt.Printf("successfully deleted '%s'\n", args[0])
	},
}

var publicObjectCmd = &cobra.Command{
	Use:   "public PATH --enable|--disable",
	Short: "Enable or disable the public access of a file or directory of the object store.",
	Long: `A public file or directory can be read by everyone without account over its public_url.
A public directory makes its whole content public, also the files, which are added later.`,
	Args: cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		if objectEnable == objectDisable {
			exitOnError(fmt.Errorf("exactly one of --enable and --disable is required"))
		}
		context, err := Login()
		exitOnError(err)
		content, err := ainari_sdk.SetObjectPublic(context, args[0], objectEnable)
		exitOnError(err)
		delete(content, "entries")
		ainarictl_common.PrintSingle(content)
	},
}

var usageObjectCmd = &cobra.Command{
	Use:   "usage",
	Short: "Get the number of objects and the used bytes of the object store of the project.",
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		exitOnError(err)
		content, err := ainari_sdk.GetObjectUsage(context)
		exitOnError(err)
		ainarictl_common.PrintSingle(content)
	},
}

var objectCmd = &cobra.Command{
	Use:   "object",
	Short: "Manage the files and directories of the object store.",
}

func Init_Object_Commands(rootCmd *cobra.Command) {
	rootCmd.AddCommand(objectCmd)

	objectCmd.AddCommand(listObjectCmd)
	objectCmd.AddCommand(mkdirObjectCmd)

	objectCmd.AddCommand(uploadObjectCmd)
	uploadObjectCmd.Flags().BoolVarP(&objectRecursive, "recursive", "r", false, "Upload a directory recursively")
	uploadObjectCmd.Flags().BoolVar(&objectOverwrite, "overwrite", false, "Replace existing files")

	objectCmd.AddCommand(downloadObjectCmd)
	objectCmd.AddCommand(moveObjectCmd)

	objectCmd.AddCommand(deleteObjectCmd)
	deleteObjectCmd.Flags().BoolVarP(&objectRecursive, "recursive", "r", false, "Delete a directory with its content")

	objectCmd.AddCommand(publicObjectCmd)
	publicObjectCmd.Flags().BoolVar(&objectEnable, "enable", false, "Enable the public access")
	publicObjectCmd.Flags().BoolVar(&objectDisable, "disable", false, "Disable the public access")

	objectCmd.AddCommand(usageObjectCmd)
}
