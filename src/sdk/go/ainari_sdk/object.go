// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_sdk

import (
	"fmt"
	"io"
	"io/fs"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"strings"
)

// objectQuery builds the query-string of an endpoint of the object store. The values are
// URL-encoded, because the paths can contain any character.
func objectQuery(path string, values url.Values) string {
	return fmt.Sprintf("%s?%s", path, values.Encode())
}

// objectChildPath returns the path of an entry within a directory of the object store.
func objectChildPath(directory, name string) string {
	if directory == "/" {
		return "/" + name
	}
	return strings.TrimSuffix(directory, "/") + "/" + name
}

// GetObject returns a file or directory of the object store of the project, a directory with its
// direct entries. The root is "/".
func GetObject(context AccessContext, path string) (map[string]interface{}, error) {
	completePath := objectQuery("v1alpha/object", url.Values{"path": []string{path}})
	return SendGet(context, context.RyokanAddress, completePath, map[string]interface{}{})
}

// CreateObjectDirectory creates a directory in the object store together with its missing
// parent-directories. An existing directory is no error.
func CreateObjectDirectory(context AccessContext, path string) (map[string]interface{}, error) {
	jsonBody := map[string]interface{}{
		"path": path,
	}
	return SendPost(context, context.RyokanAddress, "v1alpha/object/directory", jsonBody)
}

// UploadObjectFile uploads a local file into the object store under remotePath. Missing
// parent-directories are created. An existing file is only replaced with overwrite. If progress
// is not nil, it is called while the file is uploaded.
func UploadObjectFile(context AccessContext, remotePath, localPath string, overwrite bool, progress UploadProgressFunc) (map[string]interface{}, error) {
	fields := map[string]string{
		"path":      remotePath,
		"overwrite": fmt.Sprintf("%t", overwrite),
	}
	return UploadFile(context, "v1alpha/object/file", fields, localPath, progress)
}

// UploadObjectDirectory uploads a local directory recursively into the directory remotePath of
// the object store. Every file is uploaded with its path relative to localPath, empty directories
// are created as well. If progress is not nil, it is called with the remote path of every file,
// before it is uploaded. It returns the number of uploaded files and stops at the first error.
func UploadObjectDirectory(context AccessContext, remotePath, localPath string, overwrite bool, progress func(remotePath string)) (int, error) {
	uploaded := 0
	err := filepath.WalkDir(localPath, func(path string, entry fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		relative, err := filepath.Rel(localPath, path)
		if err != nil {
			return err
		}
		if relative == "." {
			return nil
		}
		target := objectChildPath(remotePath, filepath.ToSlash(relative))

		if entry.IsDir() {
			_, err := CreateObjectDirectory(context, target)
			return err
		}
		// only regular files are uploaded, symbolic links and devices are skipped
		if !entry.Type().IsRegular() {
			return nil
		}
		if progress != nil {
			progress(target)
		}
		if _, err := UploadObjectFile(context, target, path, overwrite, nil); err != nil {
			return fmt.Errorf("upload of %s failed: %w", path, err)
		}
		uploaded++
		return nil
	})
	return uploaded, err
}

// DownloadObjectFile downloads a file of the object store into a local file, which is
// overwritten, if it exists.
func DownloadObjectFile(context AccessContext, remotePath, localPath string) error {
	completePath := objectQuery("v1alpha/object/file", url.Values{"path": []string{remotePath}})
	_, err := withToken(context, func(token string) (map[string]interface{}, error) {
		return map[string]interface{}{}, downloadToFile(context, token, completePath, localPath)
	})
	return err
}

// downloadToFile streams the response of a GET-request of ryokan into a local file.
func downloadToFile(context AccessContext, token, path, localPath string) error {
	req, err := http.NewRequest("GET", fmt.Sprintf("%s/%s", context.RyokanAddress, path), nil)
	if err != nil {
		return err
	}
	req.Header.Set("Authorization", fmt.Sprintf("Bearer %s", token))

	resp, err := httpClient(context.skipTlsVerification).Do(req)
	if err != nil {
		return err
	}
	defer func() { _ = resp.Body.Close() }()

	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		body, _ := io.ReadAll(resp.Body)
		return &RequestError{StatusCode: resp.StatusCode, Err: string(body)}
	}

	file, err := os.Create(localPath)
	if err != nil {
		return fmt.Errorf("failed to create file %s: %w", localPath, err)
	}
	if _, err := io.Copy(file, resp.Body); err != nil {
		_ = file.Close()
		_ = os.Remove(localPath)
		return fmt.Errorf("download of %s broke off: %w", path, err)
	}
	return file.Close()
}

// MoveObject moves and/or renames a file or directory of the object store. The parent-directory
// of the target must exist and the target itself must not exist.
func MoveObject(context AccessContext, sourcePath, targetPath string) (map[string]interface{}, error) {
	jsonBody := map[string]interface{}{
		"source_path": sourcePath,
		"target_path": targetPath,
	}
	return SendPost(context, context.RyokanAddress, "v1alpha/object/move", jsonBody)
}

// DeleteObject deletes a file or directory of the object store. A directory, which is not empty,
// is only deleted with recursive.
func DeleteObject(context AccessContext, path string, recursive bool) (map[string]interface{}, error) {
	completePath := objectQuery("v1alpha/object", url.Values{
		"path":      []string{path},
		"recursive": []string{fmt.Sprintf("%t", recursive)},
	})
	return SendDelete(context, context.RyokanAddress, completePath, map[string]interface{}{})
}

// SetObjectPublic enables or disables the public access of a file or directory. A public entry
// can be read by everyone without account over its public_url. A public directory makes its
// whole content public.
func SetObjectPublic(context AccessContext, path string, isPublic bool) (map[string]interface{}, error) {
	jsonBody := map[string]interface{}{
		"path":      path,
		"is_public": isPublic,
	}
	return SendPut(context, context.RyokanAddress, "v1alpha/object/public", jsonBody)
}

// GetObjectUsage returns the number of files and directories and the size of all files of the
// object store of the project, which count to its quota.
func GetObjectUsage(context AccessContext) (map[string]interface{}, error) {
	return SendGet(context, context.RyokanAddress, "v1alpha/object/usage", map[string]interface{}{})
}
