# marta install

One command on a Debian/Ubuntu machine:

```bash
sudo ./install.sh
```

It writes the floor image to `/opt/marta/floor.raw`, installs the `marta`
CLI to `/usr/local/bin`, pulls the model, and runs the first-run wizard.

## Bare metal

Build a bootable image for a physical machine:

```bash
sudo ./build-floor-machine.sh /path/to/target.raw
```

Write it to USB:

```bash
sudo dd if=/path/to/target.raw of=/dev/sdX bs=4M status=progress conv=fsync
```

Boot the machine from that USB. The floor boots to a tty1 console.

## First run

The wizard asks three questions (name, model, mode) and writes
`/opt/marta/first-run.done`. Re-run any time with `marta wizard`.