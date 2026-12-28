# MyDNS

Alternative locale à Pi-hole / AdGuard Home — serveur DNS filtrant self-hosted pour homelab.

## Stack

- **Backend** : Rust + axum + moteur DNS intégré (UDP/TCP port 53)
- **Frontend** : React + Vite + Tailwind v4 + shadcn/ui
- **Base de données** : SQLite intégré, ou PostgreSQL / MongoDB externes
- **Déploiement** : Docker Compose

## Démarrage rapide (développement)

### Prérequis

- [Node.js](https://nodejs.org) ≥ 22.18
- [pnpm](https://pnpm.io/installation) 12

pnpm installe aussi la toolchain Rust et les crates : `rustup` n'est pas nécessaire.

### Commandes

```bash
pnpm install
pnpm build          # shared et frontend
pnpm lint           # oxlint : règles et vérification des types (tsrs)
pnpm format         # oxfmt
pnpm test           # tests unitaires du frontend
pnpm api:generate   # client TypeScript de l'API, à relancer après un changement de route
pnpm dev:all        # backend (port 3000, DNS 5300, données dans ./data) + frontend (port 5173)
pnpm start          # le même backend, compilé en mode release
```

Le backend est dans `apps/backend`. Voir les décisions d'architecture dans [docs/adr](docs/adr).

```bash
pnpm rust:check
pnpm rust:test
pnpm rust:test:db    # tests de stockage sur SQLite, PostgreSQL et MongoDB (Docker)
pnpm rust:lint
pnpm rust:build
pnpm test:e2e        # les 9 pages dans un navigateur, sur le vrai backend
```

## Production

```bash
cd deploy
docker compose up -d --build
```

Interface : http://localhost:3000  
Identifiants par défaut : `admin` / `changeme`

Installation sur un Raspberry Pi, avec Docker ou systemd : [docs/raspberry-pi.md](docs/raspberry-pi.md).

## Architecture

- Moteur DNS en mémoire (blocklists, cache, filtrage)
- API REST + WebSocket temps réel
- Journal de chaque requête DNS, d'abord sur disque puis en base par lots, sans perte en cas de surcharge
- SPA React servie par le même processus

Décisions d'architecture : [docs/adr](docs/adr). Performances : [docs/benchmarks.md](docs/benchmarks.md).

## Configuration

| Variable         | Défaut                            | Description                                       |
| ---------------- | --------------------------------- | ------------------------------------------------- |
| `ADMIN_USERNAME` | `admin`                           | Identifiant admin                                 |
| `ADMIN_PASSWORD` | `changeme`                        | Mot de passe admin                                |
| `JWT_SECRET`     | `dev-secret-change-me`            | Secret sessions, à changer                        |
| `DNS_PORT`       | `53`                              | Port DNS                                          |
| `DNS_BIND`       | `0.0.0.0`                         | Adresse d'écoute DNS                              |
| `HTTP_PORT`      | `3000`                            | Port interface web                                |
| `DATA_DIR`       | `/data`                           | Dossier des données                               |
| `DB_BACKEND`     | `sqlite`                          | `sqlite`, `postgres` ou `mongodb`                 |
| `DATABASE_URL`   | —                                 | Connexion PostgreSQL, obligatoire avec `postgres` |
| `MONGODB_URI`    | `mongodb://localhost:27017/mydns` | Connexion MongoDB, avec `mongodb`                 |
| `FRONTEND_DIR`   | `apps/frontend/dist`              | Dossier de l'interface compilée                   |
| `RUST_LOG`       | `info`                            | Niveau de logs                                    |
