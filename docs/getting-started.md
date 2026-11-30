# Getting started

This guide takes you from zero to a safe, read-only plan against your NetBird
organization. After that, you can apply changes and try the review workflow.

## Before you begin

You need:

- A NetBird account and an API token. Create one in the NetBird dashboard under
  **Account > Personal access tokens**.
- The peers you want to manage already enrolled in NetBird. NetState never
  creates peers. It reconciles groups, policies, posture checks, networks, DNS,
  and setup keys.
- A terminal. The examples use `sh`, but the binary also runs on macOS and
  Windows.

## 1. Install NetState

=== "Build from source"

    ```sh
    git clone https://github.com/Nkwenti-Severian-Ndongtsop/netstate.git
    cd netstate
    cargo build --release
    export PATH="$PWD/target/release:$PATH"
    netstate --version
    ```

=== "Docker"

    Use the published multi-arch image (`linux/amd64` and `linux/arm64`):

    ```sh
    docker run --rm ghcr.io/nkwenti-severian-ndongtsop/netstate:0.7.0 --version
    ```

    Mount your config directory at `/config` and pass the token for real runs:

    ```sh
    docker run --rm \
      -e NETBIRD_API_TOKEN \
      -v "$PWD:/config" \
      ghcr.io/nkwenti-severian-ndongtsop/netstate:0.7.0 plan
    ```

    Or build it locally:

    ```sh
    git clone https://github.com/Nkwenti-Severian-Ndongtsop/netstate.git
    cd netstate
    docker build -t netstate:local .
    ```

=== "Helm"

    The Kubernetes guide covers installation, secrets, and review Jobs. See
    [Kubernetes and Helm](deployment/kubernetes.md).

## 2. Export your API token

```sh
export NETBIRD_API_TOKEN=<token>
```

The token can also live in `netbird.apiToken` inside the tool config, but the
environment variable always wins. Keep the token out of git.

Check the connection before doing anything else:

```sh
netstate ping
```

You should see:

```
connected to NetBird API at https://api.netbird.io
```

## 3. Create the tool config

Create `netstate.config.json` in your working directory:

```json
{
  "resources": ["group", "policy"],
  "manualChanges": { "mode": "review" },
  "stateFile": "state.json"
}
```

What these fields mean:

| Field | Purpose |
| --- | --- |
| `resources` | The resources NetState manages. This guide uses `group` and `policy`; add `posture_check`, `network`, `nameserver_group`, `dns_settings`, or `setup_key` as you adopt them. Peers are read-only. |
| `manualChanges.mode` | `review` stages dashboard changes for a decision. `reject` reverts them automatically. |
| `stateFile` | Where the review ledger is stored. The default is `state.json`. |

If the file is missing, NetState uses defaults: review mode, no managed
resources, and `state.json`.

See the full [tool config reference](configuration/tool-config.md).

## 4. Declare your desired state

Create `server.yaml`:

```yaml
groups:
  - name: admins
    description: Administrators
    peers:
      - alice
      - bob

  - name: prod-servers
    description: Production fleet
    peers:
      - web-01
      - web-02

peers:
  - name: alice
    description: Alice's laptop
  - name: bob
    description: Bob's laptop
  - name: web-01
    description: Production web node 1
  - name: web-02
    description: Production web node 2

policies:
  - name: allow-ssh
    description: SSH from admins to production
    enabled: true
    rules:
      - name: ssh
        action: accept
        protocol: tcp
        ports: ["22"]
        bidirectional: false
        sources: [admins]
        destinations: [prod-servers]
```

A few rules to remember:

- Every peer in `groups[].peers` must also appear under `peers:`.
- Every peer must already exist in NetBird with the same name.
- A policy declares **exactly one rule**. The NetBird API currently applies only
  the first rule, so NetState rejects multi-rule policies up front.
- Names may contain any non-empty string, including spaces and unicode.

This example is intentionally minimal: it only manages groups and policies.
The [resource reference](resources/index.md) covers all eight resources, including
posture checks, networks, DNS nameserver groups, DNS settings, and setup keys.

For every field and its rules, see the [resource reference](resources/index.md).

## 5. Validate the files

```sh
netstate validate
```

Validation checks field-level rules, duplicate names, references between
resources, and the one-rule policy constraint. It makes no API calls.

## 6. Preview the changes

```sh
netstate plan
```

`plan` compares your declaration with the live organization and prints what
`apply` would do. It also stages any manual changes it finds as `pending` in
the ledger, so they appear for review.

Example output:

```
plan:
  = group admins          in sync
  = group prod-servers    in sync
  + group staging         will be created
  ! group legacy          PENDING, created outside the config file
```

## 7. Apply

```sh
netstate apply
```

NetState creates missing resources, restores declared state, and respects the
decisions in the ledger. It does not delete manual policies, networks, DNS, or
setup keys unless you explicitly discard them.

To apply and fail the command while any manual change is still pending, use:

```sh
netstate apply --fail-on-pending
```

That exits with code `2` when a decision is still needed. It is useful in CI.

## 8. Review manual changes

Suppose someone edits a group in the NetBird dashboard. Run `plan` or `apply`,
and NetState stages the change as `pending` instead of overwriting it.

List what needs a decision:

```sh
netstate review
```

Adopt the change:

```sh
netstate review --keep admins
```

Reject the change and restore the declared state:

```sh
netstate review --discard admins
```

You can resolve everything at once with `--keep-all` or `--discard-all`. Use a
resource-qualified key such as `group/admins` or `policy/allow-ssh` when a bare name
is ambiguous.

## 9. Inspect history

```sh
netstate history
```

This shows every ledger entry with its timestamps and events: `apply`,
`manual_detected`, `keep`, and `discard`.

To list only manual resources that were adopted with `keep`:

```sh
netstate history --manual-kept
```

## 10. Where to go next

- Read [Concepts](concepts.md) to understand drift and the ledger in depth.
- Use the [resource reference](resources/index.md) when writing YAML.
- Deploy with [Kubernetes and Helm](deployment/kubernetes.md) for GitOps.
- Add [Discord notifications](deployment/notifications.md) for new manual
  changes.
- Read [Setup keys](resources/setup-keys.md) before managing enrollment tokens;
  their secrets need special care.
- Verify releases with [Supply chain](deployment/supply-chain.md).
- Check [Troubleshooting](deployment/troubleshooting.md) if something fails.
