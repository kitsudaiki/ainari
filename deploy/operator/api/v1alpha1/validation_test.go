// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
//
// Licensed under the Apache License, Version 2.0 (the "License")
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//    http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

package v1alpha1_test

import (
	"context"
	"os"
	"strings"
	"testing"

	"k8s.io/apiextensions-apiserver/pkg/apis/apiextensions"
	apiextensionsv1 "k8s.io/apiextensions-apiserver/pkg/apis/apiextensions/v1"
	structuralschema "k8s.io/apiextensions-apiserver/pkg/apiserver/schema"
	"k8s.io/apiextensions-apiserver/pkg/apiserver/schema/cel"
	structuraldefaulting "k8s.io/apiextensions-apiserver/pkg/apiserver/schema/defaulting"
	"k8s.io/apimachinery/pkg/util/validation/field"
	celconfig "k8s.io/apiserver/pkg/apis/cel"
	"sigs.k8s.io/yaml"
)

// crdSchema loads the structural schema of the generated CRD, like the api-server uses it.
func crdSchema(t *testing.T) *structuralschema.Structural {
	t.Helper()
	content, err := os.ReadFile("../../config/crd/bases/ainari.cloud_ainaris.yaml")
	if err != nil {
		t.Fatalf("failed to read the CRD: %v", err)
	}
	crd := &apiextensionsv1.CustomResourceDefinition{}
	if err := yaml.Unmarshal(content, crd); err != nil {
		t.Fatalf("failed to parse the CRD: %v", err)
	}
	internal := &apiextensions.JSONSchemaProps{}
	if err := apiextensionsv1.Convert_v1_JSONSchemaProps_To_apiextensions_JSONSchemaProps(
		crd.Spec.Versions[0].Schema.OpenAPIV3Schema, internal, nil); err != nil {
		t.Fatalf("failed to convert the schema: %v", err)
	}
	schema, err := structuralschema.NewStructural(internal)
	if err != nil {
		t.Fatalf("the schema is not structural: %v", err)
	}
	return schema
}

// validate applies the defaults of the CRD to a resource and returns the errors of its CEL-rules.
func validate(t *testing.T, schema *structuralschema.Structural, resource string) field.ErrorList {
	t.Helper()
	obj := map[string]interface{}{}
	if err := yaml.Unmarshal([]byte(resource), &obj); err != nil {
		t.Fatalf("failed to parse the resource: %v", err)
	}
	structuraldefaulting.Default(obj, schema)
	validator := cel.NewValidator(schema, true, celconfig.PerCallLimit)
	errs, _ := validator.Validate(context.Background(), field.NewPath("root"), schema, obj, nil,
		celconfig.RuntimeCELCostBudget)
	return errs
}

func TestStorageNetworkValidation(t *testing.T) {
	schema := crdSchema(t)
	const base = `
apiVersion: ainari.cloud/v1alpha1
kind: Ainari
spec:
  miko:
    admin:
      id: admin
      name: admin
`
	const volumes = `
  onsen:
    backend:
      local:
        nfsExport: /var/lib/ainari/onsen-volumes
`
	const addresses = `
        storageAddresses:
          ainari-onsen: 192.168.58.17
`
	const storageNetwork = `
  sakura:
    storageNetwork:
      iface: storage0
`
	for name, test := range map[string]struct {
		resource string
		valid    bool
	}{
		"without volumes":           {base, true},
		"storage network only":      {base + storageNetwork, true},
		"volumes with network":      {base + volumes + addresses + storageNetwork, true},
		"volumes without network":   {base + volumes, false},
		"volumes without addresses": {base + volumes + storageNetwork, false},
		"volumes without interface": {base + volumes + addresses, false},
	} {
		errs := validate(t, schema, test.resource)
		if test.valid && len(errs) != 0 {
			t.Errorf("%s: the resource is rejected: %v", name, errs)
		}
		if !test.valid && (len(errs) == 0 || !strings.Contains(errs.ToAggregate().Error(), "sakura.storageNetwork.iface")) {
			t.Errorf("%s: the resource is not rejected by the storage network: %v", name, errs)
		}
	}
}
