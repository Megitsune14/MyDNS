# Installer MyDNS sur un Raspberry Pi 3B

Deux méthodes : un conteneur Docker, ou un binaire lancé par systemd. Les deux utilisent SQLite par défaut et n'ont besoin de rien d'autre.

## Docker Compose

```bash
cd deploy
cp ../.env.example .env    # puis changer ADMIN_PASSWORD et JWT_SECRET
docker compose up -d --build
```

La compilation est lourde pour un Pi 3B. Il vaut mieux construire l'image sur un ordinateur, puis la copier :

```bash
docker build --platform linux/arm64 -f deploy/Dockerfile -t mydns .
docker save mydns | ssh pi@raspberrypi docker load
```

Avec un système 32 bits, remplacer `linux/arm64` par `linux/arm/v7`.

`DNS_PORT` et `HTTP_PORT` changent les ports. Les données sont dans le volume `mydns_data`.

## Binaire et systemd

Sur un ordinateur avec Docker :

```bash
pnpm build:pi
scp dist/mydns-aarch64.tar.gz pi@raspberrypi:
```

`uname -m` sur le Pi indique l'archive à prendre : `mydns-aarch64` pour `aarch64`, `mydns-armv7` pour `armv7l`.

Sur le Pi :

```bash
tar xzf mydns-aarch64.tar.gz && cd mydns-aarch64
sudo install -m 755 mydns /usr/local/bin/mydns
sudo mkdir -p /usr/local/share/mydns
sudo cp -r www /usr/local/share/mydns/
sudo install -m 600 mydns.env /etc/mydns.env
sudo nano /etc/mydns.env    # changer ADMIN_PASSWORD et JWT_SECRET
sudo install -m 644 mydns.service /etc/systemd/system/mydns.service
sudo systemctl enable --now mydns
```

Vérifier :

```bash
systemctl status mydns
dig @127.0.0.1 example.com
dig @127.0.0.1 +tcp doubleclick.net    # 0.0.0.0 une fois les listes téléchargées
```

Le service tourne sans compte root et garde ses données dans `/var/lib/mydns`. Le dossier `query-logs` contient les requêtes en attente d'écriture dans la base (1 Go au plus) : ne pas le supprimer. Si le disque est presque plein, le DNS continue mais les nouvelles requêtes ne sont plus journalisées, avec une erreur dans les logs. Pour mettre à jour, remplacer le binaire et `www`, puis `sudo systemctl restart mydns`.

Si le port 53 est déjà pris, `sudo ss -lunp 'sport = :53'` montre par quoi.

## Autre base de données

| `DB_BACKEND` | Variable à définir                                               |
| ------------ | ---------------------------------------------------------------- |
| `sqlite`     | Aucune                                                           |
| `postgres`   | `DATABASE_URL=postgres://utilisateur:motdepasse@hôte:5432/mydns` |
| `mongodb`    | `MONGODB_URI=mongodb://hôte:27017/mydns`                         |

PostgreSQL et MongoDB consomment trop de mémoire pour un Pi 3B : les lancer sur une autre machine.

## Venir du backend Node

Le backend Rust lit la même base MongoDB, avec les mêmes documents. Avec `DB_BACKEND=mongodb` et l'ancien `MONGODB_URI`, les règles, sources, réglages, appareils, historique et mots de passe sont conservés. Il faut seulement se reconnecter une fois.

L'ancien `docker-compose.yml` lançait aussi MongoDB. Le nouveau ne le fait plus : garder ce service dans son propre fichier Compose tant que la base est utilisée. SQLite démarre vide, sans reprise des données.
