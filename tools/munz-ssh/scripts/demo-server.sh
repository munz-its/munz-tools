#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# Demo-Server für die Website-Aufnahmen (e2e/website-shots.mjs). Nur in der Linux-Testumgebung als root.
# Fünf Server web-01, web-02, db-01, staging-01, mail-01 auf 127.0.0.11 bis .15, Benutzer deploy / Demo-Passwort-1.
set -e
id deploy >/dev/null 2>&1 || useradd -m -s /bin/bash deploy
echo 'deploy:Demo-Passwort-1' | chpasswd
mkdir -p /tmp/demossh /run/sshd
[ -f /tmp/demossh/hostkey ] || ssh-keygen -q -t ed25519 -N "" -f /tmp/demossh/hostkey
cat > /tmp/demossh/sshd_config <<'EOF'
Port 22
ListenAddress 127.0.0.11
ListenAddress 127.0.0.12
ListenAddress 127.0.0.13
ListenAddress 127.0.0.14
ListenAddress 127.0.0.15
HostKey /tmp/demossh/hostkey
PasswordAuthentication yes
KbdInteractiveAuthentication no
PubkeyAuthentication yes
UsePAM no
PermitRootLogin no
StrictModes no
PidFile /tmp/demossh/sshd.pid
Subsystem sftp internal-sftp
EOF
pkill -f "sshd -f /tmp/demossh" || true; sleep 0.3
/usr/sbin/sshd -f /tmp/demossh/sshd_config -E /tmp/demossh/sshd.log
sed -i '/ web-01$\| web-02$\| db-01$\| staging-01$\| mail-01$/d' /etc/hosts
printf '127.0.0.11 web-01\n127.0.0.12 web-02\n127.0.0.13 db-01\n127.0.0.14 staging-01\n127.0.0.15 mail-01\n' >> /etc/hosts

# Eingabezeile und Befehle je Server, damit Status und Terminal echt aussehen
D=/home/deploy/demo-bin; mkdir -p $D
cat > /home/deploy/.bashrc <<'EOF'
export LANG=C.UTF-8
export PATH=/home/deploy/demo-bin:$PATH
case "$(echo $SSH_CONNECTION | cut -d' ' -f3)" in
  127.0.0.12) H=web-02;; 127.0.0.13) H=db-01;; 127.0.0.14) H=staging-01;; 127.0.0.15) H=mail-01;; *) H=web-01;;
esac
PS1='\[\e[1;32m\]deploy@'$H'\[\e[0m\]:\[\e[1;34m\]\w\[\e[0m\]\$ '
alias ls='ls --color=auto'
EOF
cp /home/deploy/.bashrc /home/deploy/.profile
cat > $D/hostname <<'EOF'
#!/bin/sh
case "$(echo $SSH_CONNECTION | cut -d' ' -f3)" in 127.0.0.12) echo web-02;; 127.0.0.13) echo db-01;; 127.0.0.14) echo staging-01;; 127.0.0.15) echo mail-01;; *) echo web-01;; esac
EOF
cat > $D/df <<'EOF'
#!/bin/sh
case "$*" in
  *-B1*) echo "Filesystem 1-blocks Used Available Capacity Mounted on"; echo "/dev/sda1 84278861824 35396780032 48882081792 42% /";;
  *) echo "Filesystem      Size  Used Avail Use% Mounted on"; echo "/dev/sda1        79G   33G   46G  42% /";;
esac
EOF
cat > $D/docker <<'EOF'
#!/bin/sh
case "$1" in
  ps) echo '{"ID":"a1b2c3d4e5f6","Names":"shop-db","Image":"postgres:17","State":"running","Status":"Up 12 days (healthy)"}'
      echo '{"ID":"b2c3d4e5f6a1","Names":"shop-redis","Image":"redis:7-alpine","State":"running","Status":"Up 12 days"}'
      echo '{"ID":"c3d4e5f6a1b2","Names":"traefik","Image":"traefik:v3.6","State":"running","Status":"Up 12 days"}';;
  *) echo "docker $*";;
esac
EOF
cat > $D/pm2 <<'EOF'
#!/bin/sh
row() { printf '│ %-2s │ %-10s │ %-7s │ %-2s │ \033[1;32m%-6s\033[0m │ %-4s │ %-7s │\n' "$1" "$2" "$3" "$4" online "$5" "$6"; }
table() {
  echo '┌────┬────────────┬─────────┬────┬────────┬──────┬─────────┐'
  echo '│ id │ name       │ mode    │ ↺  │ status │ cpu  │ memory  │'
  echo '├────┼────────────┼─────────┼────┼────────┼──────┼─────────┤'
  row 0 shop-api cluster 0 3% 182mb; row 1 shop-web cluster 1 1% 240mb; row 2 mailer fork 0 0% 96mb
  echo '└────┴────────────┴─────────┴────┴────────┴──────┴─────────┘'
}
case "$1" in
  jlist) echo '[{"pm_id":0,"name":"shop-api","monit":{"cpu":3,"memory":190840832},"pm2_env":{"status":"online","restart_time":0,"pm_uptime":1764500000000}},{"pm_id":1,"name":"shop-web","monit":{"cpu":1,"memory":251658240},"pm2_env":{"status":"online","restart_time":1,"pm_uptime":1764500000000}},{"pm_id":2,"name":"mailer","monit":{"cpu":0,"memory":100663296},"pm2_env":{"status":"online","restart_time":0,"pm_uptime":1764500000000}}]';;
  status|ls|list) table;;
  reload|restart) echo "Use --update-env to update environment variables"; echo "[PM2] Applying action reloadProcessId on app [$2](ids: [ 1 ])"; printf '[PM2] [%s](1) \033[1;32m✓\033[0m\n' "$2"; table;;
  *) echo "pm2 $*";;
esac
EOF
chmod 755 $D/*

# Projekt mit Git auf dem Server, lokaler Ordner mit build.zip
rm -rf /home/deploy/shop /home/deploy/shop.git
git init -q --bare -b main /home/deploy/shop.git
mkdir -p /home/deploy/shop/src /home/deploy/shop/public /home/deploy/shop/releases
cd /home/deploy/shop
printf 'services:\n  api:\n    image: shop-api\n' > docker-compose.yml; printf '{\n  "name": "shop"\n}\n' > package.json
echo "NODE_ENV=production" > .env; echo "console.log('shop')" > src/server.js; echo "<h1>Shop</h1>" > public/index.html
git init -q -b main && git add -A && git -c user.name=deploy -c user.email=deploy@example.com commit -qm "Shop"
git remote add origin /home/deploy/shop.git && git push -q -u origin main
chown -R deploy:deploy /home/deploy
mkdir -p /tmp/demo/shop/src /tmp/demo/shop/public && cd /tmp/demo/shop
[ -f build.zip ] || head -c 126000000 /dev/urandom > build.zip
printf '{\n  "name": "shop"\n}\n' > package.json; echo "x" > README.md; echo "x" > vite.config.ts
echo "Demo-Server bereit"
