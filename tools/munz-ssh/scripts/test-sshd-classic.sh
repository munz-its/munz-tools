#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Zweiter OpenSSH-Testserver auf 127.0.0.1:2223, der nur klassischen Schlüsseltausch kann
# (KexAlgorithms curve25519-sha256). Für die PQC-Warnung in e2e/pqc.mjs.
# Setzt test-sshd.sh voraus (Testnutzer, Host-Key). Linux, als root.
set -euo pipefail
DIR=${MUNZ_TEST_SSH_DIR:-/tmp/sshtest}
cd "$DIR"
sed -e 's/^Port 2222$/Port 2223/' \
    -e "s#^PidFile .*#PidFile $DIR/sshd-classic.pid#" \
    sshd_config > sshd_config_classic
echo "KexAlgorithms curve25519-sha256" >> sshd_config_classic
[ -f sshd-classic.pid ] && kill "$(cat sshd-classic.pid)" 2>/dev/null || true
/usr/sbin/sshd -f sshd_config_classic -E "$DIR/sshd-classic.log"
echo "Klassischer Testserver läuft auf 127.0.0.1:2223"
