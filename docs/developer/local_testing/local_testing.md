# Local test environments

Three environments run every component of ainari locally, for development and testing only. Each
page can be read without the others:

1. [Docker-compose setup](docker_compose_setup.md) (`make up local`): all components as
   docker-containers on the host, plain http, only the proxies of torii over https
2. [Kind setup](kind_setup.md) (`make up kind`): the operator on a kubernetes-cluster of one
   node in docker, https
3. [Vagrant setup](vagrant_setup.md) (`make up vagrant`): the operator on a kubernetes-cluster
   of nine virtual machines with three replicas of the control-components, https
4. [The CAs of the local setups](https_ca.md): has to be trusted once for each setup, so the
   browser and the clients accept its certificates

- All setups use the same floating ip-addresses (`10.0.0.0/24`), so only one can run at a time.
- Every setup can also be run out of a tools-container, without installing the tools on the host.

## Differences between the setups

|                                     | Docker-compose setup                  | Kind setup                                      | Vagrant setup                                           |
| ----------------------------------- | ------------------------------------- | ----------------------------------------------- | ------------------------------------------------------- |
| Start / stop                        | `make up local` / `make down local`   | `make up kind` / `make down kind`               | `make up vagrant` / `make down vagrant`                 |
| Setup-script                        | `testing/local_stack/setup_local_stack.sh`        | `testing/kind/setup_kind_stack.sh`                   | `testing/vagrant/setup_vagrant_stack.sh`                        |
| Deployment                          | `docker-compose.yml`                  | operator `deploy/operator`                      | operator `deploy/operator`                              |
| Docker-images                       | debian-based (`dockerfiles/debian_based`) | debian-based (`dockerfiles/debian_based`)   | nix-based (`dockerfiles/nix_based`), like the CI        |
| Configuration                       | `testing/local_stack/configs`          | `deploy/operator/config/samples/ainari_v1alpha1_ainari_kind.yaml` | `testing/vagrant/ainari.yaml`         |
| Runs on                             | docker-containers on the host         | one kubernetes-node in docker (kind)            | nine virtual machines with k3s (vagrant, libvirt)       |
| Nodes                               | none                                  | 1                                               | 9 (3 management, mysql, 2 onsen, gateway, 2 sakura)     |
| Database of the control-components  | sqlite-files in the containers        | mysql-server within the cluster                 | mysql-server on its own virtual machine                 |
| Replicas of the control-components  | 1                                     | 1                                               | 3, one on each management-machine                       |
| Placement of the components         | all on the host                       | all on the one node                             | on the virtual machines with their label                |
| Protocol of the api                 | http, the proxies of torii https      | https                                           | https                                                   |
| Certificates                        | own CA, `temporary_files/local`, only for the proxies | own CA, `temporary_files/kind`  | own CA, `temporary_files/vagrant`                       |
| Address of the api                  | `http://127.0.0.1:<port>`             | `https://127.0.0.1:<port>`                      | `https://192.168.56.10:<port>`                          |
| Address of the proxies of torii     | `https://<vm-uuid>.ainari.localhost:10042` | `https://<vm-uuid>.ainari.localhost:10042` | `https://<vm-uuid>.192-168-56-11.sslip.io:10042` |
| Dashboard                           | has to be deployed manually           | yes, port 11422                                 | yes, port 11422                                         |
| Network between the gateways        | docker-network `ainari-underlay` (`172.31.0.0/24`) | bridge `br-underlay` within the node (`172.31.0.0/24`) | libvirt-network `ainari-vagrant-underlay` (`192.168.57.0/24`) |
| Network of the volumes              | docker-network `ainari-storage` (`172.32.0.0/24`) | no volumes                            | libvirt-network `ainari-vagrant-storage` (`192.168.58.0/24`) |
| Uplink of the edge-gateway          | `veth-host` on the host               | `veth-kind` on the host                         | `veth-uplink` on the virtual machine `ainari-torii`     |
| Reaching the floating ip-addresses  | directly over `veth-host`             | directly over `veth-kind`                       | over the route `10.0.0.0/24 via 192.168.56.11`          |
| NAT of the virtual machines         | on the host                           | on the host                                     | on the virtual machine `ainari-torii`                   |
| Virtualization of the sakura-hosts  | kvm of the host                       | kvm of the host                                 | nested kvm within the virtual machines                  |
| Needs sudo for                      | the whole setup-script                | the veth-pair and the NAT-rules                 | only the route on the host                              |
| Tools on the host                   | docker compose, openssl               | kind, kubectl, openssl                          | vagrant-libvirt, ansible, openssl                       |
| Host-sockets for the tools-container | docker                               | docker                                          | docker, libvirt                                         |
| eBPF-support of the host-kernel     | required                              | required                                        | not required                                            |
| Resources                           | smallest                              | small                                           | about 34 GiB memory, 40 GiB disk                        |
| Time to start                       | fast                                  | a few minutes                                   | longest (virtual machines, k3s)                         |
| Suited for                          | fast development of the components    | testing the operator                            | testing a real multi-node deployment                    |
