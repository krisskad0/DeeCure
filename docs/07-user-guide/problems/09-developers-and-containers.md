# Developer problems on Ubuntu: Docker, VS Code, ports, and limits

[Docs](../../README.md) › [User guide](../README.md) › [Problems and fixes](README.md)

Docker eating the disk, the VS Code file-watch limit, busy containers, ports, open files, memory leaks, and virtual machines.

Many of these details show only in the **Expert** view. Switch the view at the top of the DeeCure window.

## Docker uses too much disk space

**Signs:** the disk fills up while you build images. `/var/lib/docker` takes tens of gigabytes.

**Why it happens:** old images, the build cache, and stopped containers stay on disk until you remove them.

**Find it in DeeCure:** **Containers & VMs › Images and Volumes** shows the unused images and the build cache, with their sizes. It also shows the disk use of each container.

**Fix it with DeeCure:**

1. To clean everything at once, click **Clean up Docker…** in **Containers & VMs › Containers**. It removes stopped containers, unused images, the build cache, and unused networks. You tick each part first. Unused volumes are listed too, but they are not ticked, because they can hold data.
2. To remove one thing, click an image or a volume in **Containers & VMs › Images and Volumes**, then click **Remove image…** or **Remove volume…**. DeeCure offers this only when no container uses it.
3. You can also click **Prune unused…** for the images, or **Remove unused…** for the build cache. **Optimize** also offers them when they free real space.
4. DeeCure shows the exact `docker` command and the space it frees before it runs.

**By hand:**

```bash
docker system df
docker container prune
docker builder prune
docker image prune -a
docker network prune
```

**Limits:** removed images are not kept. You download or build them again when you need them. A removed volume loses its data for good.

## VS Code: "System limit for number of file watchers reached" on Ubuntu

**Signs:** VS Code, a dev server, or a test watcher stops noticing file changes, or shows the error above.

**Why it happens:** Linux limits how many files all your apps can watch at once, and big projects use many.

**Find it in DeeCure:** **Operating System › Kernel** (Expert view) shows the file-watch limit, used against the maximum.

**Fix it with DeeCure:** **Optimize** shows "Your apps use N of LIMIT file watches" when the limit is close to full, and offers to **raise the limit**. It is kept after a restart, and you can undo it.

**By hand:**

```bash
cat /proc/sys/fs/inotify/max_user_watches
echo fs.inotify.max_user_watches=524288 | sudo tee /etc/sysctl.d/60-file-watches.conf
sudo sysctl --system
```

## A Docker container always uses high CPU

**Signs:** the fan runs and the laptop is slow while you develop, and a container is the cause. It can happen even when you do not use the container at all.

**Why it happens:** a container keeps running after you stop working with it. Common causes are a dev server or file watcher that polls for changes, a health check that runs every few seconds, a database doing background work, or a program stuck in a loop that keeps crashing and restarting.

**Find it in DeeCure:**

- **Containers & VMs › Containers** shows the CPU, memory, disk, and network use of each running container. A container with a high CPU number while you are not using it is the one to check.
- **Processes › Top Consumers** shows the same work from the computer's side, so you can compare it with your other apps.
- **Performance › CPU** shows the CPU use over time, so you can see whether it is busy all day or only now.

**Fix it with DeeCure:**

1. In **Containers & VMs › Containers**, click the busy container.
2. Read its newest log lines in the drawer. They often show the loop or the error.
3. Click **Stop…** or **Restart…**. DeeCure shows the `docker` command first. You can start it again with **Undo** in **Activity**.
4. If you do not need Docker today, click **Stop Docker…** in the **Docker** bar. It stops every container at once.

**By hand:** `docker stats --no-stream`, then `docker logs --tail 200 NAME` and `docker stop NAME`.

**Limits:** DeeCure shows the CPU per container, but it does not yet warn when a container stays busy for a long time.

## Docker uses memory and battery when I do not use it

**Signs:** Docker runs all day, even on days you do not develop.

**Find it in DeeCure:** the **Docker** bar in **Containers & VMs › Containers** says whether Docker is running, and whether it starts at boot, starts when a program uses it, or does not start by itself.

**Fix it with DeeCure:**

1. Click **Stop Docker…** to stop it now. It stays stopped until you start it, or until the next restart if it starts by itself.
2. Click **Turn off…** so it does not start by itself. Click **Turn on…** or **Start Docker…** when you need it again.
3. DeeCure asks for your password, because this changes a system service. You can undo it in **Activity**.

**By hand:** `sudo systemctl stop docker.service docker.socket` and `sudo systemctl disable docker.service docker.socket`.

**Limits:** these buttons work for Docker installed as a system service. Docker Desktop, rootless Docker, and the snap do not show them.

## A Docker container is open to the internet

**Signs:** a database or dev server started with `-p 5432:5432` can be reached from every network, not only from your computer.

**Find it in DeeCure:**

- DeeCure warns **"A container is open to every network"**.
- **Network › Open Ports** shows every open port, the process behind it, and who can reach it.

**Fix it with DeeCure:** DeeCure warns and explains. Publish the port on `127.0.0.1` only.

**By hand:** use `-p 127.0.0.1:5432:5432` in `docker run`, or `"127.0.0.1:5432:5432"` in Compose.

## Port already in use: which process is listening on Ubuntu?

**Signs:** "address already in use" when you start a server.

**Find it in DeeCure:** **Network › Open Ports** lists every open port with its process and who can reach it. Click the process to see its details.

**Fix it with DeeCure:** end the process in **Processes**, or stop its service in **Services**.

**By hand:** `sudo ss -ltnp | grep :8080`

## "Too many open files" on Ubuntu

**Find it in DeeCure:**

- **Operating System › Kernel** (Expert view) shows the open files of the whole system, used against the maximum.
- The details of each process show its open files against its own limit.

**Fix it with DeeCure:** DeeCure shows which process is near its limit. Raise that app's limit by hand, or fix the leak.

**By hand:** `cat /proc/sys/fs/file-nr` and `ulimit -n`.

## My app leaks memory over time on Ubuntu

**Find it in DeeCure:** **Performance › Memory** shows the memory of each app and service over 24 hours, 7 days, and 30 days, at every view level. A line that keeps going up is a leak.

**Fix it with DeeCure:** restart the app or service, and use the chart to show when it started.

## Virtual machines on Ubuntu

**Find it in DeeCure:** **Containers & VMs › Virtual Machines** lists the virtual machines (through `virsh`). In Expert, **Hardware › Firmware** shows whether the CPU supports virtualization, whether it is turned on in the firmware, and whether KVM is ready.

**By hand:** `virsh list --all` and `kvm-ok`.

---

How a fix works, and how to undo it: see [Fix a problem](../using-deecure.md#3-fix-a-problem). Every change DeeCure makes is listed in **Activity**, with **Undo** where it can be undone.
