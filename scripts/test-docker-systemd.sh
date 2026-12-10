#!/usr/bin/env bash
# The admin helper's set_docker call with real systemd, D-Bus, and polkit: stop and start
# Docker, turn it off and on again, and every undo, checked against systemctl each time.
# Docker itself is not installed: docker.service and docker.socket are small stand-ins
# (a sleeping service and a socket that starts it), which is all set_docker touches.
# It changes system units, so it only runs on a throwaway system:
#
#   make docker-systemd-test   # in a throwaway Ubuntu 24.04 container with systemd booted
set -euo pipefail
[ "${1:-}" = "--throwaway" ] && [ -n "${2:-}" ] || { echo "Usage: $0 --throwaway <deecure.deb>" >&2; exit 2; }
[ "$(id -u)" = 0 ] || { echo "$0: must run as root" >&2; exit 2; }
[ -d /run/systemd/system ] || { echo "$0: needs systemd running (scripts/systemd-container.sh)" >&2; exit 2; }
export DEBIAN_FRONTEND=noninteractive
fail() { echo "FAIL: $*" >&2; exit 1; }
# The make target passes the package as a pattern: the host cannot see /src.
# shellcheck disable=SC2086
deb="$(ls $2 | head -1)"

echo "== install DeeCure, and stand-ins for Docker's units"
apt-get install -y -qq "$(realpath "$deb")" >/dev/null
id deecure-test >/dev/null 2>&1 || useradd -m deecure-test
cat >/etc/systemd/system/docker.service <<'UNIT'
[Unit]
Description=Stand-in for Docker (test)
[Service]
ExecStart=/usr/bin/sleep infinity
[Install]
WantedBy=multi-user.target
UNIT
cat >/etc/systemd/system/docker.socket <<'UNIT'
[Unit]
Description=Stand-in for Docker's socket (test)
[Socket]
ListenStream=/run/docker-test.sock
SocketMode=0660
[Install]
WantedBy=sockets.target
UNIT
systemctl daemon-reload
# As on most desktops: Docker starts when a program uses it, and it runs now.
systemctl enable --now docker.socket >/dev/null 2>&1
systemctl start docker.service

mkdir -p /etc/polkit-1/rules.d
printf '%s\n' 'polkit.addRule(function (action, subject) {' \
  '  if (action.id.indexOf("io.github.krisskad0.deecure.") === 0 && subject.user === "deecure-test") {' \
  '    return polkit.Result.YES;' '  }' '});' >/etc/polkit-1/rules.d/50-deecure-test.rules
systemctl start polkit.service
sleep 1

call() { # json
  runuser -u deecure-test -- dbus-send --system --print-reply --reply-timeout=60000 \
    --dest=io.github.krisskad0.DeeCure.Helper /io/github/krisskad0/DeeCure/Helper \
    io.github.krisskad0.DeeCure.Helper1.Run "string:$1" 2>&1
}
# "service enabled/socket enabled service active/socket active", as systemctl says.
state() {
  printf '%s/%s %s/%s' \
    "$(systemctl is-enabled docker.service 2>/dev/null || true)" "$(systemctl is-enabled docker.socket 2>/dev/null || true)" \
    "$(systemctl is-active docker.service 2>/dev/null || true)" "$(systemctl is-active docker.socket 2>/dev/null || true)"
}
step() { # name, json, expected state
  out="$(call "$2")" || fail "$1: the helper refused: $out"
  [ "$(state)" = "$3" ] || fail "$1: expected '$3', got '$(state)'"
  echo "ok: $1 ($3)"
}

echo "== start: Docker starts when used, and runs"
[ "$(state)" = "disabled/enabled active/active" ] || fail "unexpected start: $(state)"

echo "== now: stop, then start"
step "Stop Docker now" '{"op":"set_docker","running":false}' "disabled/enabled inactive/inactive"
# systemd keeps the socket file, as for Docker's own socket; nothing may answer on it.
python3 -c 'import socket; s = socket.socket(socket.AF_UNIX); s.connect("/run/docker-test.sock")' 2>/dev/null &&
  fail "the socket still listens, so a docker command would start Docker again"
step "Start Docker now" '{"op":"set_docker","running":true}' "disabled/enabled active/active"

echo "== by start mode, each with its undo"
step "Turn off" '{"op":"set_docker","running":false,"start":"off","before":"on_use","was_running":true}' "disabled/disabled inactive/inactive"
step "Undo: on again, as before" '{"op":"set_docker","running":true,"start":"on_use","before":"off","was_running":false}' "disabled/enabled active/active"
step "Start at boot (already running)" '{"op":"set_docker","running":true,"start":"at_boot","before":"on_use","was_running":true}' "enabled/enabled active/active"
step "Undo: back to when used, still running" '{"op":"set_docker","running":true,"start":"on_use","before":"at_boot","was_running":true}' "disabled/enabled active/active"
step "Stop Docker now" '{"op":"set_docker","running":false}' "disabled/enabled inactive/inactive"
step "Do not start by itself (already stopped)" '{"op":"set_docker","running":false,"start":"off","before":"on_use","was_running":false}' "disabled/disabled inactive/inactive"
step "Undo: when used again, still stopped" '{"op":"set_docker","running":false,"start":"on_use","before":"off","was_running":false}' "disabled/enabled inactive/inactive"
step "Turn on (start at boot)" '{"op":"set_docker","running":true,"start":"at_boot","before":"on_use","was_running":false}' "enabled/enabled active/active"

echo "== the socket starts Docker when used"
systemctl stop docker.service docker.socket
systemctl start docker.socket
python3 -c 'import socket; s = socket.socket(socket.AF_UNIX); s.connect("/run/docker-test.sock")'
for _ in $(seq 1 20); do [ "$(systemctl is-active docker.service)" = active ] && break; sleep 0.2; done
[ "$(systemctl is-active docker.service)" = active ] || fail "the socket stand-in did not start the service"
echo "ok: a program that uses the socket starts it (as Docker's own units do)"

echo "== refused"
systemctl disable --now docker.socket >/dev/null 2>&1
rm /etc/systemd/system/docker.socket
systemctl daemon-reload
out="$(call '{"op":"set_docker","running":true,"start":"on_use"}')" && fail "'when used' was accepted without a socket"
echo "$out" | grep -q "no socket unit" || fail "unexpected answer: $out"
systemctl disable --now docker.service >/dev/null 2>&1
rm /etc/systemd/system/docker.service
systemctl daemon-reload
out="$(call '{"op":"set_docker","running":true}')" && fail "set_docker ran without a docker.service"
echo "$out" | grep -q "service is not on this computer" || fail "unexpected answer: $out"
echo "ok: 'when used' without a socket, and no Docker at all"

echo "== the audit log"
n="$(grep -c '"op":"set_docker"' /var/log/deecure/helper.log || true)"
[ "$n" -ge 12 ] || fail "only $n set_docker lines in the audit log"
echo "ok: $n set_docker calls logged"
echo "PASS: set_docker with systemd"
