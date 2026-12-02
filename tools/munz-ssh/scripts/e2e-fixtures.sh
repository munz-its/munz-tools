#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Testdaten für die E2E-Tests (Linux, als root, nach test-sshd.sh).
# Legt Beispieldateien auf dem Testserver und lokal an und installiert die PM2-Attrappe.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p /home/tester/projekte/website/src /home/tester/projekte/website/public
printf '#!/bin/bash\necho deploy\n' > /home/tester/projekte/website/deploy.sh
echo '{ "name": "website" }' > /home/tester/projekte/website/package.json
echo '# Website' > /home/tester/projekte/website/README.md
chown -R tester:tester /home/tester/projekte
mkdir -p /tmp/munz-local
head -c 3000000 /dev/urandom > /tmp/munz-local/dist.zip
chmod -R a+rwX /tmp/munz-local
install -m 755 "$HERE/fake-pm2.sh" /usr/local/bin/pm2
# Test-Keys für den Testnutzer der Tests lesbar machen (nur Testdaten)
chmod a+r /tmp/sshtest/user_ed25519 /tmp/sshtest/user_rsa 2>/dev/null || true
