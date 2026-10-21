# Troubleshooting

Start with the two fastest checks:

```sh
netstate ping
RUST_LOG=debug netstate plan
```

`ping` separates network and credential problems from config problems. `debug`
logs show how each resource was classified and what the API returned.

## Authentication and connectivity

| Symptom | Likely cause | Fix |
| --- | --- | --- |
| `no NetBird API token configured` | Neither `NETBIRD_API_TOKEN` nor `netbird.apiToken` is set. | Export the token or add it to the tool config. |
| `401` or `authentication failed` | The token is invalid, expired, or revoked. | Create a new token in NetBird and update the Secret. |
| `403` or `forbidden` | The token is valid but lacks permission for the operation. | Check the token's account and role. |
| Connection timeout or TLS error | The cluster cannot reach the API, or a proxy is intercepting traffic. | Check egress, DNS, and proxy settings. `netstate ping` from the same environment helps. |
| `429` or rate limited | Too many requests in a short window. | NetState retries with backoff. Reduce parallel runs or wait. |

## API errors

| Symptom | Likely cause | Fix |
| --- | --- | --- |
| `404` or `not found` | A resource NetState expected is missing. | Run `plan` again. The next run reclassifies it. |
| `400` on delete with "not found" | The resource was already deleted. | NetState treats this as success. No action needed. |
| `409` or conflict | A resource with the same name already exists. | Check for duplicates in NetBird. NetState matches by name. |
| `422` or validation | NetBird rejected a field value. | Read the API message in the error. Compare it with the resource reference. |

## Configuration and validation

| Symptom | Likely cause | Fix |
| --- | --- | --- |
| `declared peer(s) not found in NetBird` | A peer in `peers:` or `groups[].peers` is not enrolled. | Install the NetBird agent on the device, or fix the name. |
| `peer name(s) are ambiguous` | Two live peers share a name that the config uses. | Rename one peer in NetBird, or remove the name from the config. |
| `ports and port_ranges are mutually exclusive` | A rule sets both. | Use one form. |
| `protocol 'all' does not accept ports` | Ports were set on a protocol that has no ports. | Use `tcp` or `udp`, or remove the ports. |
| `at least one source group is required` | A rule has an empty `sources` or `destinations` list. | Add at least one declared group. |
| `declares N rules, but ...` | A policy has more than one rule. | Split it into one policy per rule. |
| `no ledger entry for it` | You tried to review a resource NetState has never seen. | Run `plan` or `apply` first. |
| `it is tracked as applied` | You tried to review a declared resource that is in sync. | Nothing to review. Only manual changes are reviewable. |
| `invalid field in config` | The tool config has an unknown value, such as a bad mode. | Use `review` or `reject`. |

## Pending changes

| Symptom | Likely cause | Fix |
| --- | --- | --- |
| `apply` reports `skipped, pending review` | A manual change is waiting for a decision. | Run `netstate review`, then `--keep` or `--discard`. |
| `apply --fail-on-pending` exits `2` | At least one change is still pending. | Resolve it, then run `apply` again. |
| The same change keeps coming back | You discarded it but the live state still differs. | Run `apply` after the discard so NetState restores the declared state. |
| A manual policy will not go away | Manual-new policies are never deleted automatically. | Use `netstate review --discard policy/<name>` and then `apply`. |

## Kubernetes

| Symptom | Likely cause | Fix |
| --- | --- | --- |
| `ImagePullBackOff` | The image tag does not exist or the registry is unreachable. | Check the tag and the cluster's egress. |
| The Job uses an old build | A reused tag with `IfNotPresent`. | Use an immutable tag or set `image.pullPolicy=Always`. |
| `permission denied` on `/state` | The PVC is not writable by UID 10001. | Keep `fsGroup: 10001` and check the storage class. |
| `job "netstate-reconcile" not found` | The Job finished and was deleted by its TTL. | Run `helm upgrade` again, or delete the Job before the next sync. |
| The Job never starts | The PVC is mounted by another pod, or the image is still pulling. | Check `kubectl describe pod` events. |
| ArgoCD sync does not run the Job | The Application is not syncing, or the hook annotations were removed. | Check the Application sync status and the Job annotations. |
| No Discord message | The webhook is not configured, or there are no new pending changes. | Check the logs for `notifications not configured` or `no new pending changes`. |
| The banner is missing from logs | The Job runs with `--json`. | Remove `--json` from `job.extraArgs`. |

## Debugging

### Check the ledger

```sh
netstate history
netstate review
```

The history shows every decision and event. The review list shows what is still
pending.

### Check the effective config

```sh
netstate validate
```

Validation runs the full dependency graph and field checks before any API call.

### Increase log detail

```sh
RUST_LOG=info netstate plan
RUST_LOG=debug netstate plan
RUST_LOG=trace netstate apply
```

`trace` prints raw request and response bodies. It is noisy, but it is the
fastest way to see an API rejection.

### Inspect the Kubernetes Job

```sh
kubectl -n netstate get job,pod
kubectl -n netstate describe pod -l app.kubernetes.io/instance=netstate
kubectl -n netstate logs -l app.kubernetes.io/instance=netstate --tail=-1
```

If the Job has already been cleaned up, run `helm upgrade` again or delete the
Job so the next sync recreates it.

## Still stuck?

Open an issue with:

- The command you ran.
- The NetState version (`netstate --version`).
- The relevant log lines with `RUST_LOG=debug`.
- Your config with secrets removed.
- Whether the target is hosted NetBird or self-hosted.

Never include your API token or webhook URL in an issue.
