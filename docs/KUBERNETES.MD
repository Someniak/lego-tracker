# Kubernetes

LEGO Tracker can run on Kubernetes as a single-replica Deployment with a
ReadWriteOnce volume for SQLite, behind an Ingress that terminates TLS. A Helm
chart lives in [`charts/lego-tracker`](../charts/lego-tracker).

## The short version

- **Ready for one replica** — SQLite WAL is the datastore, so the app runs as one `web` pod with a `ReadWriteOnce` PVC; do not scale it horizontally.
- **TLS at the Ingress** — the container serves HTTP on port `8000`; the Ingress controller terminates HTTPS. Caddy is only used by the Docker Compose deployment.
- **Secrets via Kubernetes** — provide `BOOTSTRAP_*` and optional provider credentials through an existing Secret or the chart values; keep them out of Git.
- **Persistent `/data`** — the PVC holds the database, images and caches; back it up with `sqlite3 .backup` or CSI `VolumeSnapshot` and treat backups as secret-bearing.
- **Helm chart included** — `charts/lego-tracker` renders the Deployment, Service, PVC, Secret, optional Ingress and probes; CI lints and templates it.

## Is it Kubernetes-ready?

Yes, for its intended single-collector workload:

- The app is one self-contained image (`ghcr.io/someniak/lego-tracker`) with the SPA baked in.
- It reads deployment configuration from environment variables (`DATABASE_URL`, `STATIC_DIR`, `BIND_ADDR`, `COOKIE_SECURE`, `RUST_LOG`, provider credentials).
- It exposes `GET /api/healthz` for liveness and readiness probes.
- It runs as uid/gid `10001`, needs no host access and writes only to `/data` (plus temporary files).
- Its chart sets a non-root security context, read-only root filesystem and a `/tmp` `emptyDir`.

Constraints to plan for:

- **Single replica only.** SQLite is a single-writer database and the volume is `ReadWriteOnce`. The Deployment uses `Recreate` strategy; `replicaCount > 1` is rejected by the chart.
- **No built-in metrics or tracing endpoint.** Logs go to stdout/stderr and health is `/api/healthz`; add a log collector/uptime monitor if you need alerting.
- **Backups are your responsibility.** See [Backups and restore](#backups-and-restore).
- **TLS is an Ingress concern.** Set `COOKIE_SECURE=true` (the chart default) and terminate HTTPS at the Ingress; plain HTTP breaks login.

## Prerequisites

- Kubernetes with a default `StorageClass` (or set `persistence.storageClass`).
- Helm 3.
- An Ingress controller (for example ingress-nginx, Traefik or a cloud load balancer).
- A TLS certificate Secret or cert-manager for automatic certificates.
- If the GHCR package is private, an image pull Secret and `imagePullSecrets`.

## Install with Helm

The chart defaults to a `ClusterIP` Service, a 1 GiB PVC and no Ingress. Set
the bootstrap password; the example placeholder is rejected by the app.

```bash
helm install lego-tracker ./charts/lego-tracker \
  --namespace lego-tracker --create-namespace \
  --set secrets.bootstrapPassword="$(openssl rand -base64 24)" \
  --set ingress.enabled=true \
  --set ingress.className=nginx \
  --set ingress.hosts[0].host=lego.example.com \
  --set ingress.tls[0].secretName=lego-tracker-tls \
  --set ingress.tls[0].hosts[0]=lego.example.com
```

With cert-manager, add its annotation instead of creating the TLS Secret by
hand:

```yaml
ingress:
  enabled: true
  className: nginx
  annotations:
    cert-manager.io/cluster-issuer: letsencrypt-prod
  hosts:
    - host: lego.example.com
      paths:
        - path: /
          pathType: Prefix
  tls:
    - secretName: lego-tracker-tls
      hosts:
        - lego.example.com
```

Upgrade or roll back with Helm:

```bash
helm upgrade --install lego-tracker ./charts/lego-tracker \
  --namespace lego-tracker --reuse-values \
  --set image.tag=v1.0.0

helm rollback lego-tracker 1 --namespace lego-tracker
```

Migrations run automatically on pod boot. Take a fresh backup before an upgrade
that includes a new migration; `Recreate` causes a short outage during the swap.

## Secrets

Recommended: create the Secret yourself (or via External Secrets/Sealed
Secrets) and point the chart at it:

```bash
kubectl -n lego-tracker create secret generic lego-tracker-secrets \
  --from-literal=BOOTSTRAP_EMAIL=collector@example.com \
  --from-literal=BOOTSTRAP_PASSWORD='replace-with-a-long-random-password' \
  --from-literal=BRICKSET_API_KEY='optional' \
  --from-literal=REBRICKABLE_API_KEY='optional' \
  --from-literal=BRICKOWL_API_KEY='optional'

helm upgrade --install lego-tracker ./charts/lego-tracker \
  --namespace lego-tracker \
  --set secrets.existingSecret=lego-tracker-secrets \
  --set ingress.enabled=true \
  --set ingress.hosts[0].host=lego.example.com
```

The app accepts these optional keys in the Secret: `BRICKSET_API_KEY`,
`BRICKSET_API_KEYS`, `REBRICKABLE_API_KEY`, `BRICKOWL_API_KEY`,
`BRICKOWL_COUNTRY`, `BRICKLINK_CONSUMER_KEY`, `BRICKLINK_CONSUMER_SECRET`,
`BRICKLINK_TOKEN_VALUE`, `BRICKLINK_TOKEN_SECRET`. They can also be saved
write-only in the in-app **Settings** screen; the database stores those app
overrides.

If `secrets.existingSecret` is empty, the chart creates a Secret from
`secrets.bootstrapEmail`, `secrets.bootstrapPassword` and any non-empty
provider key values. `secrets.bootstrapPassword` is required in that mode.

## Values

| Value | Default | Purpose |
| --- | --- | --- |
| `replicaCount` | `1` | Must stay `1`; SQLite single-writer |
| `image.repository` | `ghcr.io/someniak/lego-tracker` | Published app image |
| `image.tag` | `latest` | Pin a release, e.g. `v1.0.0` |
| `service.port` | `8000` | ClusterIP Service port |
| `ingress.enabled` | `false` | Enable the `networking.k8s.io/v1` Ingress |
| `ingress.className` | `""` | Ingress controller class |
| `ingress.annotations` | `{}` | e.g. cert-manager issuer |
| `ingress.hosts` | `lego-tracker.example.com` | Ingress host and paths |
| `ingress.tls` | `[]` | TLS Secret and hosts |
| `persistence.enabled` | `true` | Mount a PVC at `/data` |
| `persistence.existingClaim` | `""` | Reuse an existing PVC |
| `persistence.size` | `1Gi` | Requested storage size |
| `persistence.storageClass` | `""` | Cluster default StorageClass |
| `secrets.existingSecret` | `""` | Use an existing Secret instead of chart-managed one |
| `env` | `RUST_LOG=info`, `COOKIE_SECURE=true` | Non-secret environment variables |
| `resources` | `50m/32Mi` requests, `500m/128Mi` limits | Pod resources |
| `probes.*` | `/api/healthz` | Liveness/readiness settings |

The Deployment mounts `/data` from the PVC (or `emptyDir` if persistence is
disabled), mounts `/tmp` as `emptyDir`, runs as uid/gid `10001`, drops all
capabilities, disables privilege escalation and uses a read-only root
filesystem.

## Verify

```bash
kubectl -n lego-tracker get pods,svc,ingress,pvc
kubectl -n lego-tracker logs deploy/lego-tracker
kubectl -n lego-tracker port-forward svc/lego-tracker 8080:8000
curl -fsS http://127.0.0.1:8080/api/healthz
# with Ingress/TLS:
curl -fsS https://lego.example.com/api/healthz
```

Open the Ingress URL in a browser. The bootstrap account is created on first
boot; after that registration is closed.

## Backups and restore

Backups must use SQLite's online backup, not `cp` of a live file. The database
and its backups contain saved provider secrets in `app_settings`.

```bash
NS=lego-tracker
POD=$(kubectl -n "$NS" get pod -l app.kubernetes.io/name=lego-tracker -o jsonpath='{.items[0].metadata.name}')

# Consistent snapshot inside the pod, then copy it out.
kubectl -n "$NS" exec "$POD" -- sh -c \
  'sqlite3 /data/lego.db ".backup /tmp/lego-$(date +%Y%m%d-%H%M%S).db"'
kubectl -n "$NS" cp "$POD:/tmp/lego-YYYYMMDD-HHMMSS.db" ./backups/
```

Copy snapshots off-host/off-cluster and encrypt them; schedule this with a
CronJob on an operator host, a CI job, or a CSI `VolumeSnapshot` if your storage
driver supports it. Restore drill before relying on backups.

To restore, stop the Deployment, replace the database on the PVC with a helper
pod, remove stale WAL/SHM sidecars, then start it again:

```bash
NS=lego-tracker
PVC=lego-tracker
kubectl -n "$NS" scale deploy/lego-tracker --replicas=0

kubectl -n "$NS" run lego-restore --rm -it --restart=Never \
  --image=ghcr.io/someniak/lego-tracker:latest \
  --overrides="{\"spec\":{\"containers\":[{\"name\":\"lego-restore\",\"image\":\"ghcr.io/someniak/lego-tracker:latest\",\"command\":[\"sh\",\"-c\",\"sleep 3600\"],\"volumeMounts\":[{\"name\":\"data\",\"mountPath\":\"/data\"}]}],\"volumes\":[{\"name\":\"data\",\"persistentVolumeClaim\":{\"claimName\":\"$PVC\"}}]}}"

kubectl -n "$NS" cp ./backups/lego-YYYYMMDD-HHMMSS.db lego-restore:/data/lego.db
kubectl -n "$NS" exec lego-restore -- sh -c \
  'chown 10001:10001 /data/lego.db; rm -f /data/lego.db-wal /data/lego.db-shm; sqlite3 /data/lego.db "PRAGMA integrity_check;"'
kubectl -n "$NS" delete pod lego-restore
kubectl -n "$NS" scale deploy/lego-tracker --replicas=1
```

`PRAGMA integrity_check` must print `ok`. Check `https://<host>/api/healthz`,
log in and compare `/api/stats` with the backup date.

## Limits and alternatives

- Do not run multiple replicas against the same SQLite file; the chart refuses
  `replicaCount > 1`.
- If you need horizontal scaling or HA, SQLite would need to be replaced by a
  shared database; that is a separate architectural change.
- For a single Docker host, the Compose stack with Caddy in
  [`docs/OPS.MD`](OPS.MD) is simpler than Kubernetes.

## Chart layout

```text
charts/lego-tracker/
  Chart.yaml
  values.yaml
  templates/
    _helpers.tpl
    deployment.yaml
    secret.yaml
    persistence.yaml
    service.yaml
    ingress.yaml
    serviceaccount.yaml
    NOTES.txt
```

CI lints and renders the chart with Helm 3.16.2 on every pull request and push to
`main`.
