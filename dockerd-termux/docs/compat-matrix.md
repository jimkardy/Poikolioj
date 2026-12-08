# Docker feature compatibility matrix

Legend: **yes** = real, works as on a Linux host · **partial** = works with a
documented caveat · **no** = absent or faked-but-refused · **?** = not yet
measured by this project.

This table is the honest contract. `dktx doctor --json` produces the per-device
version of it; nothing here is a promise about *your* phone. Claims are inherited
from the cited projects and must be re-measured on our own artifacts in M1–M4.

Backends:

* **UML** — arm64 User-Mode Linux guest, unrooted. *Primary.*
* **ROOT** — real `dockerd` on a rooted, container-capable Android kernel. *M5.*
* **PROOT** — proot + a Docker-API shim (e.g. `udockerd`). Not built here; shown
  for comparison so users can see what they would be giving up.

| Feature | UML (unrooted) | ROOT (rooted) | PROOT shim |
|---|---|---|---|
| Genuine `dockerd` answering the socket | **yes** | **yes** | no (shim) |
| Docker Engine API over unix socket | **yes** (bridged) | yes | partial (TCP typical) |
| Genuine `docker` CLI | yes | yes | yes |
| `docker run` / `start` / `stop` / `rm` / `ps` | yes | yes | yes |
| `docker pull` from Docker Hub / OCI registry | yes | yes | yes |
| `docker push` | ? | yes | partial (single arch) |
| `docker logs`, `attach`, `exec -it` (TTY) | yes | yes | partial |
| `overlay2` image layering | **yes** (guest kernel) | yes (data-root off `/data/data`) | no (`fuse-overlayfs` needs `/dev/fuse`, root-only) |
| Container disk cost per image | shared layers | shared layers | full rootfs copy per container |
| Real PID / mount / IPC / UTS isolation | **yes** | yes | **no** |
| Network namespace + `docker0` bridge | **yes** | yes | **no** (`--net=host` only) |
| `-p host:container` port publishing | yes, via guest NAT + userspace forwarder | yes | **no** (no per-container IPs) |
| Per-container IPs / `docker network` objects | yes (guest bridge) | yes | no |
| User-defined networks | partial (basics; IPv6 reported working upstream) | yes | no |
| IPv6 container networking | partial (reported working; cosmetic dockerd route warning) | yes | no |
| `--memory`, `--cpus`, `--pids-limit` | **yes** (cgroup v2 in guest; `cpuset` depends on build) | yes | **no** |
| `docker stats` | yes | yes | no |
| `--memory-swap` / swap accounting | **no** | depends on kernel | no |
| seccomp profiles (Docker default) | **yes** (guest kernel) | yes | no |
| `--privileged` | yes within guest (still not host root) | yes | no |
| `docker build` (classic builder) | yes | yes | yes (one flat layer, no cache) |
| BuildKit builds | reported working upstream, must re-verify | yes | **no** |
| `docker compose up/down` | prefer **inside the guest**; host Compose has a Termux aarch64 crash ([compose#10511]) | host or guest | partial |
| Volumes as objects, bind mounts | yes | yes | partial |
| `docker cp`, `commit`, `save`/`load` | yes | yes | partial |
| `docker system prune` | yes | yes | partial (networks/volumes fake empty) |
| Swarm | ? (untested; upstream lists untested) | ? | no |
| Kubernetes / CRI | untested | possible | no |
| 32-bit images (armv7 / i386) | **no** natively (`CONFIG_COMPAT` off); via `qemu-user-static` + `binfmt_misc` in guest | yes (kernel-dependent) | via udocker |
| `--network host` | yes | yes | always-on, not a choice |
| systemd-based images | no (no systemd PID 1 in guest; OpenRC PID 1 hangs) | no | no |
| GPU / USB passthrough | no | device-dependent | no |
| Rootless daemon mode | **no** — guest `dockerd` is guest root | no | n/a |
| VM-grade isolation from the host | **no** — UML is not a hypervisor | yes (real kernel) | no |

## Performance shape (UML)

Directional, from the port's benchmarks and Podroid's release measurements; to be
re-measured on our artifacts:

| Workload | vs native | vs QEMU-TCG |
|---|---|---|
| pure compute | ~0.8–1.0× (native instructions) | 4× faster |
| syscall-heavy | ~25× slower per syscall than native (≈2 µs) | faster |
| page-fault heavy | ~1.77× per byte at 16 KB guest pages | faster |
| `fork`+`exec` | ~1.2 ms vs 3.2 ms native (`adb shell`) | similar |
| boot to ready | — | 2.5× faster |
| **container start** | — | **no gain** (8.2 s vs 7.6 s) |

Practical reading: builds and compilers feel fine, `docker run` of a trivial
container is slow because process startup is syscall- and fault-bound, and the
container *engine* itself is genuine.

[compose#10511]: https://github.com/docker/compose/issues/10511
