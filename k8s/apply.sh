#!/bin/sh
# Apply one folder of manifests to the cluster.
# Usage: k8s/apply.sh k8s/infra/monitoring
#   1. decrypts and applies every *.sops.yaml in the folder (secrets first),
#   2. applies the folder's kustomization.yaml.
# Decrypted secrets go straight to kubectl and are never written to disk.
set -eu
dir="${1:?usage: $0 <folder>}"

if [ -f "$dir/namespace.yaml" ]; then
  kubectl apply -f "$dir/namespace.yaml"
fi

for f in "$dir"/*.sops.yaml; do
  [ -e "$f" ] || continue
  echo "secret: $f"
  sops -d "$f" | kubectl apply -f -
done

kubectl apply -k "$dir"
