#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Startet einen lokalen OpenSSH-Testserver auf 127.0.0.1:2222 (Linux, als root).
# Danach: MUNZ_TEST_SSH_PORT=2222 cargo test --lib  (im Ordner src-tauri)
set -euo pipefail
DIR=${MUNZ_TEST_SSH_DIR:-/tmp/sshtest}
mkdir -p "$DIR" /run/sshd && cd "$DIR"
id tester >/dev/null 2>&1 || useradd -m -s /bin/bash tester
echo 'tester:Geheim-123!' | chpasswd
rm -f hostkey_ed25519* user_ed25519* user_rsa*
ssh-keygen -q -t ed25519 -N '' -f hostkey_ed25519
ssh-keygen -q -t ed25519 -N 'pass-phrase' -C test-ed -f user_ed25519
ssh-keygen -q -t rsa -b 3072 -N '' -C test-rsa -f user_rsa
install -d -o tester -g tester -m 700 /home/tester/.ssh
cat user_ed25519.pub user_rsa.pub > /home/tester/.ssh/authorized_keys
chown tester:tester /home/tester/.ssh/authorized_keys && chmod 600 /home/tester/.ssh/authorized_keys
cat > sshd_config <<CFG
Port 2222
ListenAddress 127.0.0.1
HostKey $DIR/hostkey_ed25519
PasswordAuthentication yes
KbdInteractiveAuthentication no
PubkeyAuthentication yes
UsePAM no
PermitRootLogin no
StrictModes no
PidFile $DIR/sshd.pid
# umask 0000: die Tests ändern Dateien des Testnutzers auch ohne root direkt
Subsystem sftp internal-sftp -u 0000
CFG
[ -f sshd.pid ] && kill "$(cat sshd.pid)" 2>/dev/null || true
/usr/sbin/sshd -f sshd_config -E "$DIR/sshd.log"
# Die Tests laufen auf GitHub ohne root: Test-Keys (nur Testdaten) für alle lesbar machen
chmod a+r user_ed25519 user_rsa
chmod a+rx "$DIR"
# Ein Test legt Dateien direkt im Home des Testnutzers an (nur auf dieser Testmaschine)
chmod 777 /home/tester
echo "Testserver läuft auf 127.0.0.1:2222"
