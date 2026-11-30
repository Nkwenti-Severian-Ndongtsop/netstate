# Posture checks

A NetBird posture check is a reusable set of device conditions. A policy can
require one or more posture checks for its **source groups**, so access depends
on the state of the connecting device, not only on group membership.

NetState manages posture checks completely. It creates missing checks, restores
declared conditions, and stages manual changes for review.

## Complete example

```yaml
posture_checks:
  - name: corporate-devices
    description: Recent client, approved OS, and approved locations
    checks:
      nb_version_check:
        min_version: "0.28.0"
      os_version_check:
        linux:
          min_kernel_version: "5.10"
        darwin:
          min_version: "14.0"
        windows:
          min_kernel_version: "10.0.19045"
        android:
          min_version: "13"
        ios:
          min_version: "17.0"
      geo_location_check:
        action: allow
        locations:
          - country_code: DE
            city_name: Berlin
      peer_network_range_check:
        action: allow
        ranges:
          - 192.168.1.0/24
          - 10.0.0.0/8
      process_check:
        processes:
          - linux_path: /usr/local/bin/netbird
            mac_path: /Applications/NetBird.app/Contents/MacOS/netbird
      certificate_check:
        ca_certificates:
          - |
            -----BEGIN CERTIFICATE-----
            MIIB...
            -----END CERTIFICATE-----
```

## Posture check fields

| Field | Type | Required | Default | Description |
| --- | --- | --- | --- | --- |
| `name` | string | <span class="ns-pill ns-pill--required">required</span> | none | Posture check name. Must be non-empty and unique among posture checks. |
| `description` | string | <span class="ns-pill ns-pill--optional">optional</span> | `""` | Human description. |
| `checks` | object | <span class="ns-pill ns-pill--required">required</span> | none | At least one check. |

### `name`

The posture check identity. Policies reference this name in
`source_posture_checks`.

```yaml
posture_checks:
  - name: corporate-devices
```

Any non-empty string is valid. Names must be unique among posture checks.

### `description`

A human description of what the posture check enforces.

### `checks`

An object containing one or more checks. NetState requires at least one check:
an empty posture check would not protect anything, even though the API accepts
it.

Every individual check is optional, but you must include at least one.

## Check types

### `nb_version_check`

Requires a minimum NetBird client version.

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `min_version` | string | <span class="ns-pill ns-pill--required">required</span> | Minimum NetBird client version. |

```yaml
checks:
  nb_version_check:
    min_version: "0.28.0"
```

### `os_version_check`

Requires minimum operating system versions. Include only the platforms you care
about.

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `android.min_version` | string | optional | Minimum Android version. |
| `darwin.min_version` | string | optional | Minimum macOS version. |
| `ios.min_version` | string | optional | Minimum iOS version. |
| `linux.min_kernel_version` | string | optional | Minimum Linux kernel version. |
| `windows.min_kernel_version` | string | optional | Minimum Windows kernel version. |

```yaml
checks:
  os_version_check:
    linux:
      min_kernel_version: "5.10"
    darwin:
      min_version: "14.0"
    windows:
      min_kernel_version: "10.0.19045"
```

At least one platform must be present. Each present platform must have a
non-empty version.

### `geo_location_check`

Allows or denies peers based on their geographic location.

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `action` | string | <span class="ns-pill ns-pill--required">required</span> | `allow` or `deny`. |
| `locations` | list | <span class="ns-pill ns-pill--required">required</span> | At least one location. |
| `locations[].country_code` | string | <span class="ns-pill ns-pill--required">required</span> | Two-letter ISO 3166-1 alpha-2 country code. |
| `locations[].city_name` | string | optional | City name, for a narrower match. |

```yaml
checks:
  geo_location_check:
    action: allow
    locations:
      - country_code: DE
        city_name: Berlin
      - country_code: PT
```

### `peer_network_range_check`

Allows or denies peers based on their local interface IPs or public connection
IP.

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `action` | string | <span class="ns-pill ns-pill--required">required</span> | `allow` or `deny`. |
| `ranges` | list of strings | <span class="ns-pill ns-pill--required">required</span> | At least one CIDR range. |

```yaml
checks:
  peer_network_range_check:
    action: allow
    ranges:
      - 192.168.1.0/24
      - 10.0.0.0/8
      - 2001:db8::/32
```

Each range must be valid CIDR notation. IPv4 prefixes are 0 to 32 and IPv6
prefixes are 0 to 128.

### `process_check`

Requires one or more executables to be running on the peer.

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `processes` | list | <span class="ns-pill ns-pill--required">required</span> | At least one process. |
| `processes[].linux_path` | string | optional | Executable path on Linux. |
| `processes[].mac_path` | string | optional | Executable path on macOS. |
| `processes[].windows_path` | string | optional | Executable path on Windows. |

```yaml
checks:
  process_check:
    processes:
      - linux_path: /usr/local/bin/netbird
        mac_path: /Applications/NetBird.app/Contents/MacOS/netbird
        windows_path: C:\ProgramData\NetBird\netbird.exe
```

Each process entry must have at least one non-empty path.

### `certificate_check`

Requires the peer certificate to chain to one of the given CA certificates.

| Field | Type | Required | Description |
| --- | --- | --- | --- |
| `ca_certificates` | list of strings | <span class="ns-pill ns-pill--required">required</span> | At least one PEM-encoded CA certificate. |

```yaml
checks:
  certificate_check:
    ca_certificates:
      - |
        -----BEGIN CERTIFICATE-----
        MIIB...
        -----END CERTIFICATE-----
```

Each entry must be a PEM certificate with `BEGIN CERTIFICATE` and
`END CERTIFICATE` markers. NetBird does not support this check on iOS or
Android. Mobile peers always fail it.

## Use it in a policy

Reference posture check names from a policy's `source_posture_checks` list:

```yaml
policies:
  - name: allow-ssh
    source_posture_checks:
      - corporate-devices
    rules:
      - name: ssh
        action: accept
        protocol: tcp
        ports: ["22"]
        sources: [admins]
        destinations: [prod-servers]
```

Rules:

- Every name must be declared under `posture_checks:`.
- `posture_check` must be in the tool config's `resources` list.
- A policy may reference several posture checks. All of them must pass.
- Names in the list must be unique.

Posture checks are only reconciled when `posture_check` is in `resources`.
NetState refuses to run when posture checks are declared but the resource is out
of scope, rather than silently ignoring them. It also refuses to reconcile a
policy that declares `source_posture_checks` without that scope.

## Drift behavior

| Situation | Status | What happens in `review` mode |
| --- | --- | --- |
| Posture check exists and conditions match | In sync | Nothing. |
| Posture check is declared but missing and never applied | Declared new | Created on `apply`. |
| Posture check exists live but is not declared | Manual new | Staged as `pending`. |
| Posture check exists but its conditions differ | Manual modified | Staged as `pending`. Restored when you discard. |
| Posture check was applied before and is now missing | Manual deleted | Staged as `pending`. Recreated when you discard. |

In `reject` mode, modified or deleted declared posture checks are restored, and
manual-new posture checks are deleted.

## Validation rules

- `name` must be non-empty and unique among posture checks.
- `checks` must contain at least one check.
- `nb_version_check.min_version` must not be empty.
- `os_version_check` must contain at least one platform, and each version must
  be non-empty.
- `geo_location_check.locations` must not be empty, and each country code must
  be two letters.
- `peer_network_range_check.ranges` must not be empty, and each range must be
  valid CIDR.
- `process_check.processes` must not be empty, and each process needs at least
  one path.
- `certificate_check.ca_certificates` must not be empty, and each entry must be
  a PEM certificate.
- A policy's `source_posture_checks` must reference declared posture checks.

## Common mistakes

### Referencing a posture check that is not declared

```yaml
policies:
  - name: allow-ssh
    source_posture_checks: [corporate-devices]
# posture_checks:
#   - name: corporate-devices  # missing
```

Add the posture check under `posture_checks:`.

### Forgetting to enable posture checks in the tool config

```json
{ "resources": ["group", "policy"] }
```

Add `"posture_check"`:

```json
{ "resources": ["group", "posture_check", "policy"] }
```

### Using an invalid CIDR

```yaml
ranges:
  - 10.0.0.0/33
```

IPv4 prefixes stop at 32. Use a valid range such as `10.0.0.0/8`.

### Expecting a certificate check to work on mobile

NetBird always fails the certificate check on iOS and Android. Do not combine it
with a policy that mobile peers must pass.

## CLI examples

Create or reconcile posture checks:

```sh
netstate apply
```

Preview posture check changes:

```sh
netstate plan
```

Adopt a manual posture check change:

```sh
netstate review --keep posture_check/corporate-devices
```

Restore the declared conditions:

```sh
netstate review --discard posture_check/corporate-devices
```
