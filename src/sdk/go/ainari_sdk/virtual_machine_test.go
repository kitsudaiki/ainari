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
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"sync"
	"testing"
)

// fakeBackend answers the calls of CreateFullVirtualMachine for ryokan, hanami and sakura and
// records them, while the create-call of sakura fails, if failCreate is set.
type fakeBackend struct {
	mutex      sync.Mutex
	calls      []string
	bodies     map[string]map[string]interface{}
	failCreate bool
	server     *httptest.Server
}

func newFakeBackend(t *testing.T, failCreate bool) *fakeBackend {
	backend := &fakeBackend{bodies: map[string]map[string]interface{}{}, failCreate: failCreate}
	backend.server = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		call := r.Method + " " + r.URL.Path
		body := map[string]interface{}{}
		if data, _ := io.ReadAll(r.Body); len(data) > 0 {
			if err := json.Unmarshal(data, &body); err != nil {
				t.Errorf("invalid body of %s: %v", call, err)
			}
		}
		backend.mutex.Lock()
		backend.calls = append(backend.calls, call)
		backend.bodies[call] = body
		backend.mutex.Unlock()

		switch call {
		case "POST /v1alpha/volume":
			_, _ = w.Write([]byte(`{"uuid": "new-volume"}`))
		case "POST /v1alpha/virtual_machine":
			_, _ = w.Write([]byte(`{"uuid": "vm", "torii_address": "` + backend.server.URL + `"}`))
		case "POST /v1alpha/virtual_machine/vm":
			if backend.failCreate {
				w.WriteHeader(http.StatusConflict)
				_, _ = w.Write([]byte(`{"message": "volume is not available"}`))
				return
			}
			_, _ = w.Write([]byte(`{"uuid": "task"}`))
		default:
			w.WriteHeader(http.StatusNoContent)
		}
	}))
	t.Cleanup(backend.server.Close)
	return backend
}

func (backend *fakeBackend) context() AccessContext {
	url := backend.server.URL
	return AccessContext{HanamiAddress: url, RyokanAddress: url}
}

func (backend *fakeBackend) called(call string) bool {
	backend.mutex.Lock()
	defer backend.mutex.Unlock()
	for _, c := range backend.calls {
		if c == call {
			return true
		}
	}
	return false
}

func request() VirtualMachineRequest {
	return VirtualMachineRequest{
		Name:          "my-vm",
		VmTypeUuid:    "type",
		NetworkUuid:   "network",
		ImageUuid:     "image",
		PublicKeyUuid: "key",
	}
}

func TestCreateWithLocalDisk(t *testing.T) {
	backend := newFakeBackend(t, false)
	if _, err := CreateFullVirtualMachine(backend.context(), request()); err != nil {
		t.Fatal(err)
	}
	if backend.called("POST /v1alpha/volume") {
		t.Errorf("a volume was created for a local disk")
	}
	if got := backend.bodies["POST /v1alpha/virtual_machine"]["disk_type"]; got != "LOCAL" {
		t.Errorf("disk_type: got %v", got)
	}
	if _, ok := backend.bodies["POST /v1alpha/virtual_machine/vm"]["volume_uuid"]; ok {
		t.Errorf("volume_uuid was sent for a local disk")
	}
}

func TestCreateWithNewVolume(t *testing.T) {
	backend := newFakeBackend(t, false)
	req := request()
	req.VolumeSize = 20
	if _, err := CreateFullVirtualMachine(backend.context(), req); err != nil {
		t.Fatal(err)
	}
	if got := backend.bodies["POST /v1alpha/volume"]["size"]; got != float64(20) {
		t.Errorf("size of the volume: got %v", got)
	}
	if got := backend.bodies["POST /v1alpha/virtual_machine"]["disk_type"]; got != "VOLUME" {
		t.Errorf("disk_type: got %v", got)
	}
	create := backend.bodies["POST /v1alpha/virtual_machine/vm"]
	if create["volume_uuid"] != "new-volume" || create["image_uuid"] != "image" {
		t.Errorf("create-call: got %v", create)
	}
}

func TestCreateWithExistingVolumeWithoutImage(t *testing.T) {
	backend := newFakeBackend(t, false)
	req := request()
	req.ImageUuid = ""
	req.VolumeUuid = "existing-volume"
	if _, err := CreateFullVirtualMachine(backend.context(), req); err != nil {
		t.Fatal(err)
	}
	if backend.called("POST /v1alpha/volume") {
		t.Errorf("a new volume was created for an existing one")
	}
	create := backend.bodies["POST /v1alpha/virtual_machine/vm"]
	if _, ok := create["image_uuid"]; ok || create["volume_uuid"] != "existing-volume" {
		t.Errorf("create-call: got %v", create)
	}
}

func TestFailedCreateRemovesOwnVolume(t *testing.T) {
	backend := newFakeBackend(t, true)
	req := request()
	req.VolumeSize = 20
	if _, err := CreateFullVirtualMachine(backend.context(), req); err == nil {
		t.Fatal("the failed create-call was not reported")
	}
	if !backend.called("DELETE /v1alpha/virtual_machine/vm") {
		t.Errorf("the reserved virtual machine was not deleted")
	}
	if !backend.called("DELETE /v1alpha/volume/new-volume") {
		t.Errorf("the own volume was not deleted")
	}
}

func TestFailedCreateKeepsExistingVolume(t *testing.T) {
	backend := newFakeBackend(t, true)
	req := request()
	req.ImageUuid = ""
	req.VolumeUuid = "existing-volume"
	if _, err := CreateFullVirtualMachine(backend.context(), req); err == nil {
		t.Fatal("the failed create-call was not reported")
	}
	if !backend.called("DELETE /v1alpha/virtual_machine/vm") {
		t.Errorf("the reserved virtual machine was not deleted")
	}
	if backend.called("DELETE /v1alpha/volume/existing-volume") {
		t.Errorf("the existing volume was deleted")
	}
}

func TestNewAndExistingVolumeAreRejected(t *testing.T) {
	backend := newFakeBackend(t, false)
	req := request()
	req.VolumeSize = 20
	req.VolumeUuid = "existing-volume"
	if _, err := CreateFullVirtualMachine(backend.context(), req); err == nil {
		t.Fatal("a new and an existing volume were accepted")
	}
	if len(backend.calls) != 0 {
		t.Errorf("calls were sent: %v", backend.calls)
	}
}
