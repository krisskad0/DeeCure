# Containers & VMs (`containers`)

[Docs](../../README.md) › [UI design](../README.md) › [Pages](README.md)

- Group: Running · Icon: `cube` · Status badge: {warn:Warning} (rule in [Page status rules](../04-behavior/page-status.md))
- Sub-pages: Containers, Images and volumes (Images, then Volumes), Virtual Machines. The sections below keep their old names: each is now a part of a merged sub-page, and old links scroll to it ([merged sub-pages](../../01-product/view-levels.md#fewer-tabs-for-advanced-and-expert)).

## Containers & VMs › Containers: `containers/containers`

1. **KPI row** · span 12

| Label | Value | Unit | Status badge | Subtext | Visual | Opens |
| --- | --- | --- | --- | --- | --- | --- |
| Running | 7 |  | - |   | - | - |
| Stopped | 9 |  | - |   | - | - |
| Unhealthy | 0 |  | {ok:OK} |   | - | - |
| Images | 24 |  | - |   | - | - |

2. **Docker bar**: "Docker" · span 12
- Subtitle: "Running · starts when a program uses it" (or "starts at boot", "does not start by itself"; "Not running" when stopped)
- Info: stopping Docker saves memory and battery; starting or stopping it asks for the password; Clean up removes what nothing uses, and each part is chosen first
- Source chip (Expert): `systemctl show docker.service`
- Body, one row of buttons that wraps on narrow windows:
  - Left (only with a `docker.service` unit): [Stop Docker…](act:fix:containers.stop_docker:now) or [Start Docker…](act:fix:containers.start_docker:now), and one of [Turn off…](act:fix:containers.stop_docker:boot) (running, starts by itself), [Do not start by itself…](act:fix:containers.stop_docker:boot) (stopped, starts by itself), [Start at boot…](act:fix:containers.start_docker:boot) (running, never starts by itself), [Turn on…](act:fix:containers.start_docker:boot) (stopped, never starts by itself)
  - Right (only while Docker runs): [Remove stopped (9)…](act:fix:containers.remove_stopped) when a container is stopped, and [Clean up Docker…](act:fix:containers.clean_up)
- Docker stopped: the bar says "Docker is not running, so DeeCure cannot list its containers. Start it to see them." and the KPI row, table, and networks are not shown
- Docker Desktop, rootless Docker, or the snap (no `docker.service`): no service buttons; the clean-up buttons stay while Docker runs

3. **Data table**: "Docker containers" · span 12
- Subtitle: "16 containers" · Info: "Click a container to start, stop, or restart it, and to see its logs."
- Source chip (Expert): `docker ps -a · docker stats`
- Inspect: row click opens the container drawer:
  - Title: the name · Subtitle: the image
  - Key-value list: Status (badge), Ports, and for a running container CPU and Memory
  - "Newest log lines": the last 200 lines of `docker logs`, oldest first, each with its local time; lines from the error output in the warning colour; scrolled to the newest; read again every 5 seconds. Empty: "This container has not written any log lines." A log driver that cannot be read back shows Docker's reason
  - Footer note: "Logs update every 5 seconds" · Buttons: running or restarting: [Restart…](act:fix:containers.restart) [Stop…](act:fix:containers.stop); stopped: [Start…](act:fix:containers.start); paused: none, and a line says how to resume it
- After Start, Stop, or Restart works, the fix drawer closes by itself 0.5 s after "Done", and the row shows "Up · just now", "Exited · just now", or "Restarted · just now" until Docker reports the same

| Name | Image | Status | Ports | CPU [n] | Memory [n] |
| --- | --- | --- | --- | --- | --- |
| pg-dev | `postgres:16` | {ok:Up 12 hours} | `0.0.0.0:5432→5432` {warn:Every network} | 0.2% | 142 MB |
| redis-dev | `redis:7-alpine` | {ok:Up 12 hours} | `127.0.0.1:6379→6379` | 0.1% | 12 MB |
| api-test | `node:20-alpine` | {off:Exited (0) 2 days ago} | - | - | - |

4. **Alert banner**, one per container with a port on every network: "pg-dev is reachable from every network" · span 12
- State: `warn` · Text: "Docker publishes ports with its own firewall rules, so ufw does not block them. Bind to 127.0.0.1 to keep it on this computer."

5. **Data table**: "Docker networks" · span 12
- Subtitle: "6 networks" · Info: "Click a network to see which containers use it, and to remove one you made that nothing uses."
- Source chip (Expert): `docker network ls`
- Inspect: row click opens the network drawer: Driver, Used by. Footer: [Remove network…](act:fix:containers.remove_network) only for a network you or Compose made that no container uses (running or not). Docker's own networks say "Docker does not allow removing it"; a used one says to remove its containers first

| Name | Driver | Used by | Made by |
| --- | --- | --- | --- |
| `app_default` | bridge | api, pg-dev | You or Compose |
| `old_default` | bridge | {off:Unused} | You or Compose |
| `bridge` | bridge | {off:Unused} | Docker |

## Containers & VMs › Images: `containers/images`

1. **Donut chart**: "Image storage" · span 4
- Center: "9.0" / "GB" · unit "GB"
- Under the legend: "Remove what Docker keeps that nothing uses: stopped containers, unused images, build cache, networks, and volumes you pick." and [Clean up Docker…](act:fix:containers.clean_up)

| Segment | Value | Color | Display value |
| --- | --- | --- | --- |
| In use | 5 | slot 1 | - |
| Unused | 4 | kw | - |

2. **Data table**: "Images" · span 8
- Source chip (Expert): `docker images`
- Header actions: [Prune unused…](act:fix:storage.prune_docker_images)
- Info: "Click an image to see who uses it, and to remove one that no container uses."
- Inspect: a click on an image tile or a row opens the image drawer: Size, Frees when removed (the space only this image uses), Created, Used by. Footer: [Remove image…](act:fix:containers.remove_image) only when no container uses it (running or not). The preview says whether `docker pull` gets it back (from a registry) or it is gone for good (built on this computer)

| Repository | Tag | Size [n] | Created | In use |
| --- | --- | --- | --- | --- |
| postgres | 16 | 432 MB | 3 weeks ago | ✓ |
| redis | 7-alpine | 41 MB | 1 month ago | ✓ |
| node | 20-alpine | 135 MB | 2 weeks ago | ✓ |
| node | 18 | 1.1 GB | 4 months ago | - |
| python | 3.11 | 1.0 GB | 5 months ago | - |
| mongo | 7 | 760 MB | 3 months ago | - |
| nginx | alpine | 48 MB | 2 months ago | - |
| <none> | <none> | 1.1 GB | dangling | - |

## Containers & VMs › Volumes: `containers/volumes`

1. **Data table**: "Volumes" · span 12
- Source chip (Expert): `docker volume ls · docker system df -v`
- Info: "Click a volume to see who uses it, and to remove one that no container uses."
- Inspect: a click on a bar in "Largest" or a row opens the volume drawer: Name, Size, Used by. Footer: [Remove volume…](act:fix:containers.remove_volume) only when no container uses it (running or not), under a warning: "Removing it deletes its data for good"

2. **Alert banner**: "Volumes hold data" · span 12
- State: `info` · Text: "Unused volumes may still hold databases or files you need. Click a volume to see who uses it; removing one deletes its data for good."

| Name | Driver | Size [n] | Used by |
| --- | --- | --- | --- |
| `pgdata` | local | 980 MB | pg-dev |
| `redisdata` | local | 64 MB | redis-dev |
| `api-node-modules` | local | 86 MB | api-test |

## Containers & VMs › Virtual Machines: `containers/vms`

1. **Data table**: "Virtual machines" · span 12
- Source chip (Expert): `VBoxManage list vms · virsh list --all`

| Name | Engine | Guest OS | State | vCPU [n] | Memory [n] | Disk [n] |
| --- | --- | --- | --- | --- | --- | --- |
| win11-test | VirtualBox 7.0 | Windows 11 | {off:Powered off} | 2 | 4 GB | 2.9 GB |

---

← Previous: [Scheduled Jobs](11-jobs.md) · [Index](README.md) · Next: [Packages](13-packages.md) →

**Images and Volumes (current layout):** Images starts with chips (named, unnamed leftovers with their size, in use) and shows named images as tiles (name, tag and size, "used by N" or "not in use" greyed), with all images under **Show all**. Volumes starts with chips (in use, unused with their size) and shows the 8 largest as bars, with all volumes under **Show all**.

