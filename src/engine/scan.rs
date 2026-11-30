use std::collections::HashMap;

use crate::api::client::NetBirdClient;
use crate::api::dns_settings::DnsSettingsBody;
use crate::api::networks::LiveNetwork;
use crate::config::server::ServerConfig;
use crate::config::tool::ToolConfig;
use crate::engine::diff::{
    classify_dns_settings, classify_groups, classify_nameserver_groups, classify_networks,
    classify_policies, classify_posture_checks, classify_setup_keys, ResourceStatus,
};
use crate::engine::state::{
    dns_settings_spec_hash, nameserver_group_spec_hash, network_spec_hash, now_epoch_secs,
    policy_spec_hash, posture_check_spec_hash, setup_key_spec_hash, Decision, HistoryEvent, Ledger,
    Origin,
};
use crate::engine::{
    dependency,
    kinds::{
        KIND_DNS_SETTINGS, KIND_GROUP, KIND_NAMESERVER_GROUP, KIND_NETWORK, KIND_POLICY,
        KIND_POSTURE_CHECK, KIND_SETUP_KEY,
    },
};
use crate::errors::NetstateError;
use crate::resources::dns_settings::declared_dns_settings_spec;
use crate::resources::nameserver_group::declared_nameserver_group_spec;
use crate::resources::network::declared_network_spec;
use crate::resources::policy::declared_policy_spec;
use crate::resources::setup_key::declared_setup_key_spec;

/// Result of a read-only analysis pass over the live org.
#[derive(Debug)]
pub struct Scan {
    /// Classification of every relevant resource (declared first per kind,
    /// then live-only resources of the same kind, in config/API order).
    pub statuses: Vec<ResourceStatus>,
    /// Live group name → API id, for reconciling group membership and policy
    /// rule references (empty when groups are out of scope).
    pub group_id_by_name: HashMap<String, String>,
    /// Live peer name → API id, for reconciling group membership.
    pub peer_id_by_name: HashMap<String, String>,
    /// Live policy name → API id, for reconciling policies.
    pub policy_id_by_name: HashMap<String, String>,
    /// Live posture check name → API id, for policy source references.
    pub posture_check_id_by_name: HashMap<String, String>,
    /// Live network name → API id, for reconciling nested resources/routers.
    pub network_id_by_name: HashMap<String, String>,
    /// Live networks with their nested resources and routers.
    pub live_networks: Vec<LiveNetwork>,
    /// Live nameserver group name → API id.
    pub nameserver_group_id_by_name: HashMap<String, String>,
    /// Live account-level DNS settings (None when out of scope).
    pub live_dns_settings: Option<DnsSettingsBody>,
    /// Live setup key name → API id.
    pub setup_key_id_by_name: HashMap<String, String>,
    /// Live policy name → posture check ids. Used to preserve references when
    /// posture checks are out of the managed scope.
    pub live_policy_posture_checks: HashMap<String, Vec<String>>,
    /// Whether posture checks are in the tool's managed scope.
    pub posture_checks_managed: bool,
    /// Manual changes newly staged as `pending` by this analysis. Empty on a
    /// re-run that discovers no fresh drift. Drives out-of-band notifications
    /// so a given change alerts exactly once.
    pub new_pending: Vec<NewPending>,
}

/// A manual change that was newly staged as `pending` during this analysis —
/// the signal for an out-of-band (e.g. Discord) notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPending {
    pub kind: &'static str,
    pub name: String,
    /// Human-readable description of the drift (mirrors the ledger history).
    pub detail: String,
}

/// Analyze the live org against declared config and align the ledger.
///
/// This is the shared brain behind both `plan` (read-only report) and
/// `apply` (executes decisions). It:
/// 1. validates declared config and the full dependency graph, fail-fast,
/// 2. fetches live resources for every enabled kind, in parallel,
/// 3. verifies every declared peer actually exists in NetBird,
/// 4. classifies drift per kind,
/// 5. stages `pending` decisions for unresolved manual changes and records
///    declared/applied hashes in the ledger.
///
/// The caller decides whether to persist the in-memory ledger afterwards.
pub async fn scan(
    client: &NetBirdClient,
    server: &ServerConfig,
    tool: &ToolConfig,
    ledger: &mut Ledger,
) -> Result<Scan, NetstateError> {
    let group_enabled = scope_enabled(tool, KIND_GROUP);
    let policy_enabled = scope_enabled(tool, KIND_POLICY);
    let posture_check_enabled = scope_enabled(tool, KIND_POSTURE_CHECK);
    let network_enabled = scope_enabled(tool, KIND_NETWORK);
    let nameserver_group_enabled = scope_enabled(tool, KIND_NAMESERVER_GROUP);
    let dns_settings_enabled = scope_enabled(tool, KIND_DNS_SETTINGS);
    let setup_key_enabled = scope_enabled(tool, KIND_SETUP_KEY);

    if !group_enabled
        && !policy_enabled
        && !posture_check_enabled
        && !network_enabled
        && !nameserver_group_enabled
        && !dns_settings_enabled
        && !setup_key_enabled
    {
        tracing::info!(
            "no resource kinds are in scope (add \"group\", \"policy\", \
             \"posture_check\", \"network\", \"nameserver_group\", \
             \"dns_settings\", and/or \"setup_key\" to the tool config's \
             resources list to enable reconciliation)"
        );
        return Ok(Scan {
            statuses: Vec::new(),
            group_id_by_name: HashMap::new(),
            peer_id_by_name: HashMap::new(),
            policy_id_by_name: HashMap::new(),
            posture_check_id_by_name: HashMap::new(),
            network_id_by_name: HashMap::new(),
            live_networks: Vec::new(),
            nameserver_group_id_by_name: HashMap::new(),
            live_dns_settings: None,
            setup_key_id_by_name: HashMap::new(),
            live_policy_posture_checks: HashMap::new(),
            posture_checks_managed: posture_check_enabled,
            new_pending: Vec::new(),
        });
    }

    // Declaring posture checks without enabling the kind would silently ignore
    // them, so fail loudly instead.
    if !posture_check_enabled && !server.posture_checks.is_empty() {
        return Err(NetstateError::Unreconcilable(format!(
            "{} posture check(s) are declared, but \"posture_check\" is not in \
             the tool config's resources list. Add \"posture_check\" to resources, \
             or remove the posture_checks block.",
            server.posture_checks.len()
        )));
    }

    // A policy can only reference posture checks when NetState is allowed to
    // manage them. Failing here is clearer than silently preserving or
    // clearing the references.
    if !posture_check_enabled {
        if let Some(policy) = server
            .policies
            .iter()
            .find(|p| !p.source_posture_checks.is_empty())
        {
            return Err(NetstateError::Unreconcilable(format!(
                "policy '{}' declares source_posture_checks, but \"posture_check\" \
                 is not in the tool config's resources list. Add \"posture_check\" \
                 to resources, or remove the policy's posture check references.",
                policy.name
            )));
        }
    }

    // Fail fast, before any network call, if the declaration is invalid.
    // The graph is validated in full regardless of scope so that mutually
    // referenced declarations are caught even when one kind is out of scope.
    dependency::validate_declarations(server)?;

    // Groups are needed to reconcile policies (rule sources/destinations must
    // resolve to group ids), networks (resource/routing group ids), and
    // nameserver groups (distribution group ids). Peers are needed for group
    // membership and for network router peer references.
    let groups_needed = group_enabled
        || policy_enabled
        || network_enabled
        || nameserver_group_enabled
        || dns_settings_enabled
        || setup_key_enabled;
    let peers_needed = group_enabled || network_enabled;

    let (
        live_groups,
        live_peers,
        live_policies,
        live_posture_checks,
        live_networks,
        live_nameserver_groups,
        live_dns_settings,
        live_setup_keys,
    ) = tokio::try_join!(
        async {
            if groups_needed {
                client.list_groups().await
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if peers_needed {
                client.list_peers().await
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if policy_enabled {
                client.list_policies().await
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if posture_check_enabled {
                client.list_posture_checks().await
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if network_enabled {
                client.list_live_networks().await
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if nameserver_group_enabled {
                client.list_nameserver_groups().await
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if dns_settings_enabled {
                client.get_dns_settings().await.map(Some)
            } else {
                Ok(None)
            }
        },
        async {
            if setup_key_enabled {
                client.list_setup_keys().await
            } else {
                Ok(Vec::new())
            }
        },
    )?;

    let group_id_by_name: HashMap<String, String> = live_groups
        .iter()
        .map(|g| (g.name.clone(), g.id.clone()))
        .collect();

    let peer_id_by_name: HashMap<String, String> = live_peers
        .iter()
        .map(|p| (p.name.clone(), p.id.clone()))
        .collect();

    let policy_id_by_name: HashMap<String, String> = live_policies
        .iter()
        .map(|p| (p.name.clone(), p.id.clone()))
        .collect();

    let posture_check_id_by_name: HashMap<String, String> = live_posture_checks
        .iter()
        .map(|c| (c.name.clone(), c.id.clone()))
        .collect();

    let posture_check_names_by_id: HashMap<String, String> = live_posture_checks
        .iter()
        .map(|c| (c.id.clone(), c.name.clone()))
        .collect();

    let network_id_by_name: HashMap<String, String> = live_networks
        .iter()
        .map(|n| (n.network.name.clone(), n.network.id.clone()))
        .collect();

    let nameserver_group_id_by_name: HashMap<String, String> = live_nameserver_groups
        .iter()
        .map(|g| (g.name.clone(), g.id.clone()))
        .collect();

    let setup_key_id_by_name: HashMap<String, String> = live_setup_keys
        .iter()
        .map(|k| (k.name.clone(), k.id.clone()))
        .collect();

    let group_names_by_id: HashMap<String, String> = live_groups
        .iter()
        .map(|g| (g.id.clone(), g.name.clone()))
        .collect();

    let peer_names_by_id: HashMap<String, String> = live_peers
        .iter()
        .map(|p| (p.id.clone(), p.name.clone()))
        .collect();

    let live_policy_posture_checks: HashMap<String, Vec<String>> = live_policies
        .iter()
        .map(|p| (p.name.clone(), p.source_posture_checks.clone()))
        .collect();

    // Live group membership: group name → sorted member peer names. Built by
    // inverting the per-peer `groups` array from the peers API.
    let mut group_members: HashMap<String, Vec<String>> = HashMap::new();
    if groups_needed && peers_needed {
        for peer in &live_peers {
            for group_ref in &peer.groups {
                group_members
                    .entry(group_ref.name.clone())
                    .or_default()
                    .push(peer.name.clone());
            }
        }
        for members in group_members.values_mut() {
            members.sort();
        }
    }

    // Every declared peer must exist in NetBird: netstate never creates
    // peers, so a missing one is an unreconcilable declaration, not drift.
    if peers_needed {
        let missing: Vec<&str> = server
            .peers
            .iter()
            .filter(|p| !peer_id_by_name.contains_key(&p.name))
            .map(|p| p.name.as_str())
            .collect();
        if !missing.is_empty() {
            return Err(NetstateError::Unreconcilable(format!(
                "declared peer(s) not found in NetBird: {}. \
                 netstate never creates peers — install the NetBird agent on \
                 those devices (or remove/rename them in the declaration).",
                missing.join(", ")
            )));
        }
    }

    // NetBird allows duplicate peer names, but netstate identifies peers by
    // name. A name shared by more than one live peer cannot be reconciled
    // unambiguously, so fail fast instead of silently picking one (which
    // would misclassify group membership). Only names the declaration relies
    // on (declared peers and declared group members) are checked.
    if peers_needed {
        let mut name_counts: HashMap<&str, usize> = HashMap::new();
        for peer in &live_peers {
            *name_counts.entry(peer.name.as_str()).or_insert(0) += 1;
        }
        let mut required: std::collections::HashSet<&str> =
            server.peers.iter().map(|p| p.name.as_str()).collect();
        for group in &server.groups {
            required.extend(group.peers.iter().map(String::as_str));
        }
        let mut ambiguous: Vec<&str> = required
            .into_iter()
            .filter(|name| name_counts.get(name).copied().unwrap_or(0) > 1)
            .collect();
        ambiguous.sort();
        if !ambiguous.is_empty() {
            return Err(NetstateError::Unreconcilable(format!(
                "peer name(s) are ambiguous: {} match(es) more than one live \
                 peer. NetBird allows duplicate peer names, but netstate \
                 identifies peers by name, so it cannot reconcile membership \
                 for a name shared by multiple peers. Rename the duplicate \
                 peer(s) in NetBird, or remove them from the declaration.",
                ambiguous.join(", ")
            )));
        }
    }

    let mut statuses: Vec<ResourceStatus> = Vec::new();
    if posture_check_enabled {
        statuses.extend(classify_posture_checks(
            &server.posture_checks,
            &live_posture_checks,
            ledger,
        ));
    }
    if group_enabled {
        statuses.extend(classify_groups(
            &server.groups,
            &live_groups,
            &group_members,
            ledger,
        ));
    }
    if policy_enabled {
        let posture_names = if posture_check_enabled {
            Some(&posture_check_names_by_id)
        } else {
            None
        };
        statuses.extend(classify_policies(
            &server.policies,
            &live_policies,
            posture_names,
            ledger,
        ));
    }
    if network_enabled {
        statuses.extend(classify_networks(
            &server.networks,
            &live_networks,
            &group_names_by_id,
            &peer_names_by_id,
            ledger,
        ));
    }
    if nameserver_group_enabled {
        statuses.extend(classify_nameserver_groups(
            &server.nameserver_groups,
            &live_nameserver_groups,
            &group_names_by_id,
            ledger,
        ));
    }
    if dns_settings_enabled {
        if let Some(live) = &live_dns_settings {
            statuses.extend(classify_dns_settings(
                server.dns_settings.as_ref(),
                live,
                &group_names_by_id,
                ledger,
            ));
        }
    }
    if setup_key_enabled {
        statuses.extend(classify_setup_keys(
            &server.setup_keys,
            &live_setup_keys,
            &group_names_by_id,
            ledger,
        ));
    }

    let new_pending = stage_ledger(server, &statuses, ledger);

    Ok(Scan {
        statuses,
        group_id_by_name,
        peer_id_by_name,
        policy_id_by_name,
        posture_check_id_by_name,
        network_id_by_name,
        live_networks,
        nameserver_group_id_by_name,
        live_dns_settings,
        setup_key_id_by_name,
        live_policy_posture_checks,
        posture_checks_managed: posture_check_enabled,
        new_pending,
    })
}

/// Align ledger entries with the current classification without touching the
/// live org. Records declared/applied hashes and stages pending decisions for
/// unresolved manual changes.
///
/// Returns the manual changes that were *newly* staged as `pending` this run
/// (a `manual_detected` history event was appended). A drift already staged
/// and unresolved is left alone — it is not reported again, so a caller can
/// notify exactly once per change.
pub fn stage_ledger(
    server: &ServerConfig,
    statuses: &[ResourceStatus],
    ledger: &mut Ledger,
) -> Vec<NewPending> {
    let mut new_pending: Vec<NewPending> = Vec::new();

    // Bookkeeping for declared resources: keep declared_hash fresh and record
    // applied state for resources confirmed in sync.
    for group in &server.groups {
        let key = Ledger::key(KIND_GROUP, &group.name);
        let hash = crate::engine::state::group_spec_hash(&group.name, &group.peers);
        let entry = ledger.entry_mut_or_default(&key);
        entry.declared_hash = Some(hash.clone());

        if is_in_sync(statuses, KIND_GROUP, &group.name) {
            entry.applied_hash = Some(hash);
            entry.origin = Origin::Declared;
            entry.decision = Decision::Applied;
        }
    }

    for policy in &server.policies {
        let key = Ledger::key(KIND_POLICY, &policy.name);
        let hash = policy_spec_hash(&declared_policy_spec(policy));
        let entry = ledger.entry_mut_or_default(&key);
        entry.declared_hash = Some(hash.clone());

        if is_in_sync(statuses, KIND_POLICY, &policy.name) {
            entry.applied_hash = Some(hash);
            entry.origin = Origin::Declared;
            entry.decision = Decision::Applied;
        }
    }

    for check in &server.posture_checks {
        let key = Ledger::key(KIND_POSTURE_CHECK, &check.name);
        let hash = posture_check_spec_hash(&check.checks);
        let entry = ledger.entry_mut_or_default(&key);
        entry.declared_hash = Some(hash.clone());

        if is_in_sync(statuses, KIND_POSTURE_CHECK, &check.name) {
            entry.applied_hash = Some(hash);
            entry.origin = Origin::Declared;
            entry.decision = Decision::Applied;
        }
    }

    for network in &server.networks {
        let key = Ledger::key(KIND_NETWORK, &network.name);
        let hash = network_spec_hash(&declared_network_spec(network));
        let entry = ledger.entry_mut_or_default(&key);
        entry.declared_hash = Some(hash.clone());

        if is_in_sync(statuses, KIND_NETWORK, &network.name) {
            entry.applied_hash = Some(hash);
            entry.origin = Origin::Declared;
            entry.decision = Decision::Applied;
        }
    }

    for group in &server.nameserver_groups {
        let key = Ledger::key(KIND_NAMESERVER_GROUP, &group.name);
        let hash = nameserver_group_spec_hash(&declared_nameserver_group_spec(group));
        let entry = ledger.entry_mut_or_default(&key);
        entry.declared_hash = Some(hash.clone());

        if is_in_sync(statuses, KIND_NAMESERVER_GROUP, &group.name) {
            entry.applied_hash = Some(hash);
            entry.origin = Origin::Declared;
            entry.decision = Decision::Applied;
        }
    }

    if let Some(settings) = &server.dns_settings {
        let key = Ledger::key(KIND_DNS_SETTINGS, "default");
        let hash = dns_settings_spec_hash(&declared_dns_settings_spec(settings));
        let entry = ledger.entry_mut_or_default(&key);
        entry.declared_hash = Some(hash.clone());

        if is_in_sync(statuses, KIND_DNS_SETTINGS, "default") {
            entry.applied_hash = Some(hash);
            entry.origin = Origin::Declared;
            entry.decision = Decision::Applied;
        }
    }

    for setup_key in &server.setup_keys {
        let key = Ledger::key(KIND_SETUP_KEY, &setup_key.name);
        let hash = setup_key_spec_hash(&declared_setup_key_spec(setup_key));
        let entry = ledger.entry_mut_or_default(&key);
        entry.declared_hash = Some(hash.clone());

        if is_in_sync(statuses, KIND_SETUP_KEY, &setup_key.name) {
            entry.applied_hash = Some(hash);
            entry.origin = Origin::Declared;
            entry.decision = Decision::Applied;
        }
    }

    // Stage pending decisions for un-resolved manual changes, appending a
    // history event only when this drift was not already staged.
    for status in statuses {
        if !status.is_manual() {
            continue;
        }
        let key = Ledger::key(status.kind(), status.name());
        let entry = ledger.entry_mut_or_default(&key);
        entry.origin = Origin::Manual;

        let resolved = matches!(entry.decision, Decision::Keep | Decision::Discard);
        if resolved {
            continue;
        }

        let already_pending = entry.decision == Decision::Pending
            && entry
                .history
                .last()
                .is_some_and(|h| h.event == "manual_detected");
        entry.decision = Decision::Pending;
        if !already_pending {
            let detail = status_description(status);
            entry.history.push(HistoryEvent {
                at: now_epoch_secs(),
                event: "manual_detected".to_string(),
                detail: detail.clone(),
            });
            new_pending.push(NewPending {
                kind: status.kind(),
                name: status.name().to_string(),
                detail,
            });
        }
    }

    new_pending
}

fn is_in_sync(statuses: &[ResourceStatus], kind: &str, name: &str) -> bool {
    statuses.iter().any(
        |s| matches!(s, ResourceStatus::InSync { kind: k, name: n } if *k == kind && n == name),
    )
}

/// Whether the given resource kind is within the tool's management scope.
pub fn scope_enabled(tool: &ToolConfig, kind: &str) -> bool {
    !tool.resources.is_empty() && tool.resources.iter().any(|r| r == kind)
}

/// Human description of a manual-drift status, recorded in the ledger.
fn status_description(status: &ResourceStatus) -> String {
    match status {
        ResourceStatus::ManualNew { kind, name } => {
            format!("{kind} '{name}' created outside the config file")
        }
        ResourceStatus::ManualModified {
            kind,
            name,
            declared,
            live,
        } => format!(
            "{kind} '{name}' modified outside the config file (declared: {}, live: {})",
            display_members(declared),
            display_members(live)
        ),
        ResourceStatus::ManualDeleted { kind, name } => {
            format!("{kind} '{name}' deleted outside the config file")
        }
        ResourceStatus::InSync { .. } | ResourceStatus::DeclaredNew { .. } => String::new(),
    }
}

/// Compact, readable rendering of a member list for history/plan output.
pub fn display_members(members: &[String]) -> String {
    if members.is_empty() {
        "<none>".to_string()
    } else {
        members.join(", ")
    }
}
