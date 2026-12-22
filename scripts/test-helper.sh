#!/usr/bin/env bash
# End-to-end test of the admin helper with a real system D-Bus and polkit.
# It installs packages and changes system files, so it only runs on a throwaway system:
#
#   make helper-test        # in a clean Ubuntu 24.04 container
set -euo pipefail
[ "${1:-}" = "--throwaway" ] && [ -n "${2:-}" ] || { echo "Usage: $0 --throwaway <deecure.deb>" >&2; exit 2; }
[ "$(id -u)" = 0 ] || { echo "$0: must run as root" >&2; exit 2; }
export DEBIAN_FRONTEND=noninteractive
fail() { echo "FAIL: $*" >&2; exit 1; }

echo "== install"
apt-get update -qq >/dev/null
apt-get install -y -qq dbus polkitd sudo "$(realpath "$2")" >/dev/null
id deecure-test >/dev/null 2>&1 || useradd -m deecure-test
id stranger >/dev/null 2>&1 || useradd -m stranger

echo "== kernel packages can be installed and removed through the helper"
# These two make /lib/modules read-only for apt (a kernel update once failed half way).
unit=/usr/lib/systemd/system/deecure-helper.service
[ -f "$unit" ] || unit=/lib/systemd/system/deecure-helper.service
! grep -Eq '^(ProtectKernelModules|ProtectKernelLogs|ProtectSystem|RestrictSUIDSGID)=' "$unit" || fail "the helper's unit stops apt from installing some packages"
! grep -Eq '^ProtectHome=(yes|read-only|tmpfs)' "$unit" || fail "the helper's unit stops the home repair from giving files back"
echo "ok: nothing in the helper's unit blocks writing /lib/modules, installing setuid programs, or the home repair"

echo "== start the system bus and polkit"
mkdir -p /run/dbus
dbus-daemon --system --fork
/usr/lib/polkit-1/polkitd --no-debug >/tmp/polkitd.log 2>&1 &
# In this test, polkit approves DeeCure actions for deecure-test only (no password box here).
cat >/etc/polkit-1/rules.d/50-deecure-test.rules <<'RULE'
polkit.addRule(function (action, subject) {
  if (action.id.indexOf("io.github.krisskad0.deecure.") === 0 && subject.user === "deecure-test") {
    return polkit.Result.YES;
  }
});
RULE
for i in $(seq 1 50); do dbus-send --system --dest=org.freedesktop.PolicyKit1 --print-reply /org/freedesktop/PolicyKit1/Authority org.freedesktop.DBus.Peer.Ping >/dev/null 2>&1 && break; sleep 0.2; done

call() { # user, json
  su "$1" -s /bin/sh -c "dbus-send --system --print-reply --reply-timeout=120000 --dest=io.github.krisskad0.DeeCure.Helper /io/github/krisskad0/DeeCure/Helper io.github.krisskad0.DeeCure.Helper1.Run string:'$2'" 2>&1
}

echo "== an approved action runs"
out="$(call deecure-test '{"op":"clean_apt_cache"}')" || fail "clean_apt_cache: $out"
echo "$out" | grep -q '"message"' || fail "no result: $out"
echo "ok: apt cache cleaned through the helper"

echo "== bad inputs are refused"
out="$(call deecure-test '{"op":"restart_service","unit":"cron.service; reboot"}')" && fail "a bad unit name was accepted"
echo "$out" | grep -q "not a service name" || fail "unexpected answer: $out"
out="$(call deecure-test '{"op":"rm_rf","path":"/"}')" && fail "an unknown operation was accepted"
echo "$out" | grep -qi "unknown call" || fail "unexpected answer: $out"
out="$(call deecure-test '{"op":"empty_trash"}')" && fail "a user-level call was run as root"
out="$(call deecure-test '{"op":"set_docker","running":false,"start":"off","before":"at_boot"}')" && fail "set_docker ran without a docker.service"
echo "$out" | grep -q "service is not on this computer" || fail "unexpected answer: $out"
echo "ok: bad unit, unknown operation, user-level call, and Docker without its service refused"

echo "== a user polkit does not approve is refused"
out="$(call stranger '{"op":"clean_apt_cache"}')" && fail "an unapproved user ran an action"
echo "$out" | grep -qi "AccessDenied\|not authorized" || fail "unexpected answer: $out"
echo "ok: refused"

echo "== a failed step puts the edited file back"
mkdir -p /etc/UPower
printf '[UPower]\nPercentageAction=2\nCriticalPowerAction=HybridSleep\n' >/etc/UPower/UPower.conf
cp /etc/UPower/UPower.conf /tmp/upower.before
# There is no systemd in this container, so restarting UPower fails after the edit.
out="$(call deecure-test '{"op":"set_battery_action","action":"PowerOff","percent":5}')" && echo "(systemctl worked here)"
cmp -s /etc/UPower/UPower.conf /tmp/upower.before || { grep -q "PowerOff" /etc/UPower/UPower.conf && echo "$out" | grep -q '"undo"' || fail "UPower.conf changed without an undo record"; }
echo "ok: UPower.conf is either unchanged or changed with an undo record"

echo "== system repairs (docs/01-product/system-breakage)"
# Files in a home that belong to root go back to the person; a planted link is never followed.
home=/home/deecure-test
mkdir -p "$home/.config/dconf" "$home/.cache/sub"
echo x >"$home/.cache/sub/file"
ln -sf /etc/shadow "$home/.cache/sub/shadow-link"
chown -R root:root "$home/.config/dconf" "$home/.cache"
out="$(call deecure-test '{"op":"fix_home_ownership"}')" || fail "fix_home_ownership: $out"
[ "$(stat -c %U "$home/.cache/sub/file")" = deecure-test ] || fail "a root-owned file in the home was not given back"
[ "$(stat -c %U "$home/.config/dconf")" = deecure-test ] || fail "~/.config/dconf was not given back"
[ "$(stat -c %U:%G /etc/shadow)" = root:shadow ] || fail "a link in the home led the repair to /etc/shadow"
out="$(call stranger '{"op":"fix_home_ownership"}')" && fail "an unapproved user ran the home repair"
echo "ok: home files given back, links not followed"
# nofail goes on one fstab line, and the undo puts the file back.
cp /etc/fstab /tmp/fstab.before 2>/dev/null || touch /tmp/fstab.before
printf 'UUID=0000-dead /mnt/usb ext4 defaults 0 2\n' >>/etc/fstab
cp /etc/fstab /tmp/fstab.with-usb
out="$(call deecure-test '{"op":"set_fstab_nofail","target":"/mnt/usb"}')" || fail "set_fstab_nofail: $out"
grep -q "/mnt/usb.*defaults,nofail" /etc/fstab || fail "nofail was not added"
out="$(call deecure-test '{"op":"set_fstab_nofail","target":"/"}')" && fail "nofail was added to /"
out="$(call deecure-test '{"op":"restore_backup","file":"/etc/fstab"}')" || fail "restore_backup: $out"
cmp -s /etc/fstab /tmp/fstab.with-usb || fail "the undo did not put fstab back"
cp /tmp/fstab.before /etc/fstab
echo "ok: nofail added to one line and taken back"
# A source for another release is turned off by name, and back on.
echo "deb http://archive.ubuntu.com/ubuntu jammy main" >/etc/apt/sources.list.d/deecure-test.list
out="$(call deecure-test '{"op":"set_apt_source","file":"deecure-test.list","enabled":false}')" || fail "set_apt_source: $out"
[ -f /etc/apt/sources.list.d/deecure-test.list.disabled ] || fail "the source was not turned off"
out="$(call deecure-test '{"op":"set_apt_source","file":"../../../etc/passwd","enabled":false}')" && fail "a path was accepted as a source file"
out="$(call deecure-test '{"op":"set_apt_source","file":"deecure-test.list.disabled","enabled":true}')" || fail "turning the source back on: $out"
rm -f /etc/apt/sources.list.d/deecure-test.list
echo "ok: source off and on, paths refused"
# A broken sudoers.d file: the daily read reports it, the repair turns it off, and it is not
# turned back on while it is still broken.
printf 'this is not sudoers\n' >/etc/sudoers.d/deecuretest
chmod 0440 /etc/sudoers.d/deecuretest
/usr/libexec/deecure/deecure-helper --health-reads || fail "--health-reads failed"
grep -q '"sudoers":{"errors":\[".*deecuretest' /run/deecure/admin-health.json || fail "the sudoers error is not in the health file: $(cat /run/deecure/admin-health.json)"
grep -q '"admins":{' /run/deecure/admin-health.json || fail "the admin count is not in the health file"
out="$(call deecure-test '{"op":"set_sudoers_file","file":"deecuretest","enabled":false}')" || fail "set_sudoers_file: $out"
[ -f /etc/sudoers.d/deecuretest.disabled ] || fail "the sudoers file was not turned off"
out="$(call deecure-test '{"op":"set_sudoers_file","file":"deecuretest.disabled","enabled":true}')" && fail "a broken sudoers file was turned back on"
rm -f /etc/sudoers.d/deecuretest.disabled
echo "ok: sudoers error read daily, broken file turned off and kept off"
# Permissions go back to Ubuntu's; packages outside the core list are refused.
chmod 0777 /var/tmp
out="$(call deecure-test '{"op":"reset_permissions","path":"/var/tmp"}')" || fail "reset_permissions: $out"
[ "$(stat -c %a /var/tmp)" = 1777 ] || fail "/var/tmp is $(stat -c %a /var/tmp)"
out="$(call deecure-test '{"op":"reset_permissions","path":"/home"}')" && fail "a path outside the list was changed"
out="$(call deecure-test '{"op":"restore_packages","packages":["vim"]}')" && fail "a package outside the core list was installed"
echo "ok: /var/tmp back to 1777; other paths and packages refused"

echo "== every call is in the audit log"
lines=$(wc -l </var/log/deecure/helper.log)
[ "$lines" -ge 6 ] || fail "only $lines audit lines"
grep -q '"ok":true' /var/log/deecure/helper.log || fail "no successful call logged"
grep -q '"message":"not authorized"' /var/log/deecure/helper.log || fail "refusal not logged"
if grep -q '\$y\$\|\$6\$' /var/log/deecure/helper.log; then fail "a password hash reached the log"; fi
echo "ok: $lines audit lines"

echo "== read-outs"
out="$(su deecure-test -s /bin/sh -c "dbus-send --system --print-reply --dest=io.github.krisskad0.DeeCure.Helper /io/github/krisskad0/DeeCure/Helper io.github.krisskad0.DeeCure.Helper1.Read string:accounts string:" 2>&1)" || fail "accounts read-out: $out"
echo "$out" | grep -q "deecure-test" || fail "accounts read-out lacks the user: $out"
echo "$out" | grep -q '\$y\$\|\$6\$' && fail "a password hash left the helper"
out="$(su deecure-test -s /bin/sh -c "dbus-send --system --print-reply --dest=io.github.krisskad0.DeeCure.Helper /io/github/krisskad0/DeeCure/Helper io.github.krisskad0.DeeCure.Helper1.Read string:smart string:../../etc/shadow" 2>&1)" && fail "a path was accepted as a disk"
out="$(su deecure-test -s /bin/sh -c "dbus-send --system --print-reply --dest=io.github.krisskad0.DeeCure.Helper /io/github/krisskad0/DeeCure/Helper io.github.krisskad0.DeeCure.Helper1.Read string:nvme string:sda" 2>&1)" && fail "a SATA disk was accepted for NVMe details"
out="$(su deecure-test -s /bin/sh -c "dbus-send --system --print-reply --dest=io.github.krisskad0.DeeCure.Helper /io/github/krisskad0/DeeCure/Helper io.github.krisskad0.DeeCure.Helper1.Read string:bios_settings string:x" 2>&1)" && fail "an argument was accepted by a read-out that takes none"
out="$(su deecure-test -s /bin/sh -c "dbus-send --system --print-reply --dest=io.github.krisskad0.DeeCure.Helper /io/github/krisskad0/DeeCure/Helper io.github.krisskad0.DeeCure.Helper1.Read string:bios_settings string:" 2>&1)" || fail "BIOS settings read-out: $out"
echo "ok: account status without hashes; paths refused as disks; arguments checked per read-out"

echo "== kept power settings at boot (deecure-power.service)"
mkdir -p /etc/deecure
# A battery no computer here has: the same checks as in the app refuse it, so /sys is never
# written (the container's /sys is also read-only).
printf '{"settings":{"charge_limits:BAT9":{"call":{"op":"set_charge_limits","battery":"BAT9","start":null,"stop":80},"original":{"op":"set_charge_limits","battery":"BAT9","start":null,"stop":100}}}}' >/etc/deecure/power.json
chmod 0666 /etc/deecure/power.json
/usr/libexec/deecure/deecure-helper --apply-saved 2>/dev/null && fail "a settings file others can change was trusted"
chmod 0644 /etc/deecure/power.json
if su deecure-test -s /bin/sh -c "/usr/libexec/deecure/deecure-helper --apply-saved" 2>/dev/null; then fail "apply-saved ran without root"; fi
/usr/libexec/deecure/deecure-helper --apply-saved || fail "apply-saved failed"
r="$(cat /run/deecure/power-boot.json)"
case "$r" in *'"setting":"charge_limits:BAT9"'*'"ok":false'* | *'"ok":false'*'"setting":"charge_limits:BAT9"'*) ;; *) false ;; esac || fail "the missing battery was not reported: $(cat /run/deecure/power-boot.json)"
grep -q '"ApplySaved"' /var/log/deecure/helper.log || fail "the boot run was not in the audit log"
echo "ok: only a root-only file is used, and each setting's result is reported"

echo "== daily health reads (deecure-health.timer)"
if su deecure-test -s /bin/sh -c "/usr/libexec/deecure/deecure-helper --health-reads" 2>/dev/null; then fail "--health-reads ran without root"; fi
/usr/libexec/deecure/deecure-helper --health-reads || fail "--health-reads failed"
r="$(cat /run/deecure/admin-health.json)"
case "$r" in *'"drives":['*'"ssh_root_password":'*) ;; *) fail "unexpected health file: $r" ;; esac
[ "$(stat -c %a /run/deecure/admin-health.json)" = 644 ] || fail "the health file is not readable by everyone or is writable by others"
grep -q '"HealthReads"' /var/log/deecure/helper.log || fail "the health reads were not in the audit log"
echo "ok: root only, a readable result file, and an audit line"
echo "== automatic updates (deecure-update.timer)"
# No network needed: an unsafe settings file is refused, and "off" does nothing.
printf '{"auto": true, "check": "daily", "channel": "prerelease"}' >/etc/deecure/update.json
chmod 0666 /etc/deecure/update.json
/usr/libexec/deecure/deecure-helper --auto-update 2>/dev/null && fail "an update settings file others can change was trusted"
grep -q "must be a plain file owned by root" /run/deecure/update-result.json || fail "the refusal is not in the result file"
rm -f /run/deecure/update-result.json
printf '{"auto": false}' >/etc/deecure/update.json
chmod 0644 /etc/deecure/update.json
/usr/libexec/deecure/deecure-helper --auto-update || fail "auto-update with automatic updates off failed"
[ -e /run/deecure/update-result.json ] && fail "auto-update did something although it is off"
rm -f /etc/deecure/update.json
echo "ok: only a root-only file is used, and nothing happens while automatic updates are off"
echo "PASS: helper end to end"
