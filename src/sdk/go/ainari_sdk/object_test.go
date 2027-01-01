// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_sdk

import (
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"sort"
	"sync"
	"testing"
)

// fakeObjectStore is a fake ryokan, which stores the uploaded files in memory.
type fakeObjectStore struct {
	mutex       sync.Mutex
	files       map[string][]byte
	directories map[string]bool
	overwrites  map[string]bool
	requests    []string
}

func (s *fakeObjectStore) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	s.mutex.Lock()
	defer s.mutex.Unlock()
	s.requests = append(s.requests, r.Method+" "+r.URL.Path+"?"+r.URL.RawQuery)

	switch {
	case r.Method == "POST" && r.URL.Path == "/v1alpha/object/file":
		file, _, err := r.FormFile("file")
		if err != nil {
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		content, _ := io.ReadAll(file)
		path := r.FormValue("path")
		s.files[path] = content
		s.overwrites[path] = r.FormValue("overwrite") == "true"
		_ = json.NewEncoder(w).Encode(map[string]interface{}{"path": path})
	case r.Method == "POST" && r.URL.Path == "/v1alpha/object/directory":
		var body map[string]string
		_ = json.NewDecoder(r.Body).Decode(&body)
		s.directories[body["path"]] = true
		_ = json.NewEncoder(w).Encode(map[string]interface{}{"path": body["path"]})
	case r.Method == "GET" && r.URL.Path == "/v1alpha/object/file":
		content, ok := s.files[r.URL.Query().Get("path")]
		if !ok {
			w.WriteHeader(http.StatusNotFound)
			return
		}
		_, _ = w.Write(content)
	case r.Method == "DELETE" && r.URL.Path == "/v1alpha/object":
		path := r.URL.Query().Get("path")
		if r.URL.Query().Get("recursive") != "true" {
			w.WriteHeader(http.StatusConflict)
			return
		}
		delete(s.directories, path)
		w.WriteHeader(http.StatusNoContent)
	default:
		w.WriteHeader(http.StatusNotFound)
	}
}

func startFakeObjectStore(t *testing.T) (*fakeObjectStore, AccessContext) {
	t.Helper()
	store := &fakeObjectStore{
		files:       map[string][]byte{},
		directories: map[string]bool{},
		overwrites:  map[string]bool{},
	}
	server := httptest.NewServer(store)
	t.Cleanup(server.Close)
	return store, AccessContext{RyokanAddress: server.URL}
}

func TestUploadAndDownloadObjectFile(t *testing.T) {
	store, context := startFakeObjectStore(t)
	local := filepath.Join(t.TempDir(), "file.txt")
	if err := os.WriteFile(local, []byte("content"), 0o600); err != nil {
		t.Fatal(err)
	}

	// the path can contain characters, which have to be encoded in the query
	remote := "/dir/a b&c=d.txt"
	if _, err := UploadObjectFile(context, remote, local, true, nil); err != nil {
		t.Fatal(err)
	}
	if string(store.files[remote]) != "content" || !store.overwrites[remote] {
		t.Errorf("unexpected upload: %v %v", store.files, store.overwrites)
	}

	target := filepath.Join(t.TempDir(), "download.txt")
	if err := DownloadObjectFile(context, remote, target); err != nil {
		t.Fatal(err)
	}
	if content, _ := os.ReadFile(target); string(content) != "content" {
		t.Errorf("unexpected download %q", content)
	}

	var requestError *RequestError
	err := DownloadObjectFile(context, "/missing", target)
	if !errors.As(err, &requestError) || requestError.StatusCode != http.StatusNotFound {
		t.Errorf("expected 404, got %v", err)
	}
}

func TestUploadObjectDirectory(t *testing.T) {
	store, context := startFakeObjectStore(t)
	local := t.TempDir()
	for _, dir := range []string{"sub", "empty"} {
		if err := os.MkdirAll(filepath.Join(local, dir), 0o700); err != nil {
			t.Fatal(err)
		}
	}
	for _, file := range []string{"a.txt", "sub/b.txt"} {
		if err := os.WriteFile(filepath.Join(local, file), []byte(file), 0o600); err != nil {
			t.Fatal(err)
		}
	}

	var progress []string
	count, err := UploadObjectDirectory(context, "/target", local, false, func(path string) {
		progress = append(progress, path)
	})
	if err != nil {
		t.Fatal(err)
	}
	if count != 2 || len(progress) != 2 {
		t.Errorf("expected 2 uploads, got %d with progress %v", count, progress)
	}
	if string(store.files["/target/sub/b.txt"]) != "sub/b.txt" {
		t.Errorf("unexpected files %v", store.files)
	}
	var directories []string
	for directory := range store.directories {
		directories = append(directories, directory)
	}
	sort.Strings(directories)
	if len(directories) != 2 || directories[0] != "/target/empty" || directories[1] != "/target/sub" {
		t.Errorf("unexpected directories %v", directories)
	}

	// into the root
	if _, err := UploadObjectDirectory(context, "/", local, false, nil); err != nil {
		t.Fatal(err)
	}
	if _, ok := store.files["/a.txt"]; !ok {
		t.Errorf("file was not uploaded into the root: %v", store.files)
	}
}

func TestDeleteObject(t *testing.T) {
	store, context := startFakeObjectStore(t)
	if _, err := DeleteObject(context, "/dir", true); err != nil {
		t.Fatal(err)
	}
	if last := store.requests[len(store.requests)-1]; last != "DELETE /v1alpha/object?path=%2Fdir&recursive=true" {
		t.Errorf("unexpected request %s", last)
	}
	if _, err := DeleteObject(context, "/dir", false); err == nil {
		t.Error("expected a conflict without recursive")
	}
}
