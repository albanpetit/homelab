# cluster-0 (k3s)

Manifests of the k3s cluster `cluster-0` (node-0 for now). This folder is the
source of truth: if a node is lost, reinstall k3s and re-apply everything.

| Folder                 | Contents                                                   |
| ---------------------- | ---------------------------------------------------------- |
| `infra/monitoring/`    | kube-prometheus-stack (Prometheus, Grafana) and dashboards |
| `infra/cloudflared/`   | Cloudflare Tunnel `cluster-0`, pointing to Traefik         |
| `infra/traefik/`       | Settings added to the Traefik installed by k3s             |
| `node/`                | Files to install on the nodes themselves (AppArmor)        |
| `apps/`                | One folder (and one namespace) per public app              |

## Tools on the Mac

```
brew install kubectl helm sops age gitleaks
```

`kubectl` uses `~/.kube/config`, copied from `/etc/rancher/k3s/k3s.yaml` on
node-0 with `server:` set to `https://192.168.1.24:6443`. Never commit it.

## Secrets

Secrets are committed **encrypted** with [SOPS](https://github.com/getsops/sops)
and [age](https://github.com/FiloSottile/age). Rules are in `/.sops.yaml`:
any `k8s/**/*.sops.yaml` file has its `data` / `stringData` values encrypted.

- The private key is only on the Mac, in
  `~/Library/Application Support/sops/age/keys.txt`. **Keep a copy in the
  password manager**: without it, the secrets cannot be decrypted.
- Create a secret: write `name.sops.yaml` in plain text, then run
  `sops -e -i name.sops.yaml` **before** `git add`.
- Edit a secret: `sops name.sops.yaml` (decrypts in the editor, re-encrypts on save).

The pre-commit hook (`.githooks/pre-commit`) runs gitleaks and refuses any
`kind: Secret` that is not an encrypted `*.sops.yaml`. Install it once per clone:

```
ln -sf ../../.githooks/pre-commit .git/hooks/pre-commit
```

## Apply

`apply.sh` decrypts the folder's secrets straight into `kubectl` (nothing
written to disk), then applies its `kustomization.yaml`:

```
k8s/apply.sh k8s/infra/monitoring
k8s/apply.sh k8s/infra/traefik
k8s/apply.sh k8s/infra/cloudflared
```

Apply `infra/monitoring` first: it installs the Prometheus Operator CRDs that
the apps' `ServiceMonitor`s need.

## Monitoring

Grafana is on the LAN at `http://192.168.1.24:3000` (anonymous read-only,
home dashboard "Bureau"). The admin password is in
`infra/monitoring/grafana-admin.sops.yaml`.

To add a dashboard, drop its JSON in `infra/monitoring/dashboards/` and add an
entry to the `configMapGenerator` of `infra/monitoring/kustomization.yaml`.

## Cloudflare Tunnel

The tunnel `cluster-0` is remotely managed: its public hostnames are set in the
Cloudflare dashboard, all with service `http://traefik.kube-system.svc.cluster.local:80`.
Traefik then routes each hostname to its app through an `Ingress`.
The old tunnel of serveur-0 keeps running during the migration, so each
hostname can be moved (and moved back) one at a time.

Its token goes in `infra/cloudflared/token.sops.yaml` (a placeholder until the
tunnel exists). Paste it with `sops k8s/infra/cloudflared/token.sops.yaml`.

## AppArmor on Ubuntu 26.04

The default container profile blocks signals between processes of a same
container, which hangs MySQL. `node/apparmor-k3s-default` fixes it. Install it
on each node before applying `apps/defijulesverne` (commands in the file).

## Isolation between apps

- Each public namespace has a `network-policy.yaml`: an app accepts requests
  from Traefik only, and reaches the internet but not the other apps, the nodes
  or the home network. A new app needs its own.
- Traefik is not exposed on the home network and accepts the tunnel only.
- These namespaces enforce the `restricted` Pod Security level: pods that run
  as root or keep extra privileges are refused.
