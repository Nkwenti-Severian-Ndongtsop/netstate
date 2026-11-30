# ArgoCD

NetState is built for GitOps. The Helm chart runs reconciliation as an ArgoCD
**Sync hook**, so a config change triggers a short Job and the Job disappears
when it succeeds.

## How the hook works

When ArgoCD syncs the Application:

1. It applies the ConfigMap, Secret, and PVC at sync wave `0`.
2. It creates the reconcile Job at sync wave `1`.
3. The Job runs `netstate apply`.
4. ArgoCD waits for the Job to complete.
5. The Job is deleted because its hook policy is `HookSucceeded`.

The sync waves guarantee that the Job reads the current ConfigMap and can write
to the PVC.

```mermaid
sequenceDiagram
    participant Git
    participant ArgoCD
    participant K8s
    participant NetBird
    Git->>ArgoCD: config change
    ArgoCD->>K8s: apply ConfigMap, Secret, PVC (wave 0)
    ArgoCD->>K8s: create reconcile Job (wave 1)
    K8s->>NetBird: netstate apply
    NetBird-->>K8s: result
    K8s-->>ArgoCD: Job complete
    ArgoCD->>K8s: delete Job
```

## Application from the OCI chart

ArgoCD 2.6 and newer can pull a Helm chart from an OCI registry.

```yaml
apiVersion: argoproj.io/v1alpha1
kind: Application
metadata:
  name: netstate
  namespace: argocd
  finalizers:
    - resources-finalizer.argocd.argoproj.io
spec:
  project: default
  destination:
    server: https://kubernetes.default.svc
    namespace: netstate
  source:
    repoURL: ghcr.io/nkwenti-severian-ndongtsop/charts
    chart: netstate
    targetRevision: 0.7.0
    helm:
      values: |
        existingSecret:
          name: netstate-secrets
        serverConfig: |
          groups:
            - name: admins
              peers: [alice, bob]
          peers:
            - name: alice
            - name: bob
          policies: []
  syncPolicy:
    automated:
      prune: true
      selfHeal: true
    syncOptions:
      - CreateNamespace=true
```

## Application from a git checkout

If you prefer to vendor the chart in your config repo, point ArgoCD at the chart
path and use a values file.

```yaml
apiVersion: argoproj.io/v1alpha1
kind: Application
metadata:
  name: netstate
  namespace: argocd
spec:
  project: default
  destination:
    server: https://kubernetes.default.svc
    namespace: netstate
  source:
    repoURL: https://github.com/your-org/your-config-repo.git
    path: charts/netstate
    targetRevision: main
    helm:
      valueFiles:
        - values.yaml
  syncPolicy:
    automated:
      prune: true
      selfHeal: true
    syncOptions:
      - CreateNamespace=true
```

## Secrets with ArgoCD

Do not put the NetBird token or the Discord webhook in the Application values.
Create a Secret outside ArgoCD and reference it:

```yaml
existingSecret:
  name: netstate-secrets
```

Good options for creating that Secret:

- External Secrets Operator, backed by your cloud secret manager.
- SealedSecrets, committed as encrypted manifests.
- SOPS with age or KMS.

## Polling and webhooks

By default, ArgoCD polls the repository about every three minutes. For near
real-time syncs, configure a Git webhook from GitHub or GitLab to ArgoCD. The
sync then starts seconds after a merge.

## Pending changes and sync status

By default, a new manual change does not fail the sync. NetState stages it as
`pending`, skips it, and optionally posts a Discord message. The ArgoCD
Application stays healthy.

If you want a pending change to turn the Application red, add the hard gate:

```yaml
job:
  extraArgs:
    - --fail-on-pending
```

The Job then exits with code `2`, the sync fails, and the team sees it in
ArgoCD. Resolve the change with a review Job, then sync again.

## Manual review

Review is a human decision, so it is not a Sync hook. Run a one-off Job with the
same ConfigMap and PVC. The [Kubernetes guide](kubernetes.md#review-a-manual-change)
includes a complete manifest.

## Notes

- A plain `helm install` also runs the Job immediately. The ArgoCD annotations
  only change how ArgoCD treats it during a sync.
- The Job is idempotent. Running it on every sync is safe.
- Keep the PVC. Deleting it deletes the review ledger and the decisions in it.
- If the sync runs while a review Job holds the PVC, the reconcile Job may wait.
  Run reviews between syncs.
