#![cfg_attr(verus_keep_ghost, feature(proc_macro_hygiene))]
//! Decisions shared by native catalog validation and the graph queries.
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Index zero denotes no admissible action. Every declared outcome must agree.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (covered && choices.len() > 0 && choices@[0] != 0 &&
        forall|j:int| 0 <= j < choices.len() ==> #[trigger] choices@[j] == choices@[0])
))]
pub fn can_stop(covered: bool, choices: &[usize]) -> bool {
    if !covered || choices.is_empty() || choices[0] == 0 {
        return false;
    }
    let mut i = 1usize;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            1 <= i <= choices.len(),
            forall|j:int| 0 <= j < i ==> #[trigger] choices@[j] == choices@[0],
        decreases choices.len() - i
    ))]
    while i < choices.len() {
        if choices[i] != choices[0] {
            return false;
        }
        i += 1;
    }
    true
}

/// Neither a stale positive observation nor an unreadable objection grants trust.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        (result == 0) == !(authority && scope),
        (result == 1) == (authority && scope && positive && current && readable && !withdrawn),
        (result == 2) == (authority && scope && !positive && !corrected),
        (result == 3) == (authority && scope && ((positive && !(current && readable && !withdrawn)) || (!positive && corrected)))
))]
pub fn observation(
    authority: bool,
    scope: bool,
    positive: bool,
    current: bool,
    readable: bool,
    withdrawn: bool,
    corrected: bool,
) -> u8 {
    if !authority || !scope {
        0
    } else if positive && current && readable && !withdrawn {
        1
    } else if !positive && !corrected {
        2
    } else {
        3
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (supported && !opposed)
))]
pub fn may_reuse(supported: bool, opposed: bool) -> bool {
    supported && !opposed
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (version == 2 || allow_v1 && version == 1)
))]
pub fn catalog_schema(version: u64, allow_v1: bool) -> bool {
    version == 2 || allow_v1 && version == 1
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (fields && repository && requirements)
))]
pub fn catalog_header(fields: bool, repository: bool, requirements: bool) -> bool {
    fields && repository && requirements
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        (result == 0) == (valid && owned && !duplicate && title),
        (result == 1) == !valid,
        (result == 2) == (valid && !owned),
        (result == 3) == (valid && owned && duplicate),
        (result == 4) == (valid && owned && !duplicate && !title)
))]
pub fn requirement_error(valid: bool, owned: bool, duplicate: bool, title: bool) -> u8 {
    if !valid {
        1
    } else if !owned {
        2
    } else if duplicate {
        3
    } else if !title {
        4
    } else {
        0
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        (result == 0) == (slug && fields && content && criteria && evidence),
        (result == 1) == !slug,
        (result == 2) == (slug && !fields),
        (result == 3) == (slug && fields && !content),
        (result == 4) == (slug && fields && content && !criteria),
        (result == 5) == (slug && fields && content && criteria && !evidence)
))]
pub fn contract_error(
    slug: bool,
    fields: bool,
    content: bool,
    criteria: bool,
    evidence: bool,
) -> u8 {
    if !slug {
        1
    } else if !fields {
        2
    } else if !content {
        3
    } else if !criteria {
        4
    } else if !evidence {
        5
    } else {
        0
    }
}

/// A node is reached exactly when it is the query root or a previously
/// reached prerequisite points to it. Reject an edge to an unprocessed node.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        result.is_some() == (forall|j:int| 0 <= j < deps.len() ==> #[trigger] deps@[j] < visited.len()),
        result matches Some(value) ==> value == (root || exists|j:int| 0 <= j < deps.len()
            && #[trigger] deps@[j] < visited.len() && visited@[deps@[j] as int])
))]
pub fn impacted(root: bool, deps: &[usize], visited: &[bool]) -> Option<bool> {
    let mut index = 0;
    let mut hit = root;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant index <= deps.len(),
            forall|j:int| 0 <= j < index ==> #[trigger] deps@[j] < visited.len(),
            hit == (root || exists|j:int| 0 <= j < index
                && #[trigger] deps@[j] < visited.len() && visited@[deps@[j] as int]),
        decreases deps.len() - index
    ))]
    while index < deps.len() {
        let dep = deps[index];
        if dep >= visited.len() {
            return None;
        }
        hit = hit || visited[dep];
        index += 1;
    }
    Some(hit)
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (v2 && removed && (ready || historical))
))]
pub fn admits_definition(v2: bool, removed: bool, ready: bool, historical: bool) -> bool {
    v2 && removed && (ready || historical)
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (state_valid && change_valid && (planned || evidence_present) && (!historical || source_valid))
))]
pub fn delivery_fields(
    state_valid: bool,
    change_valid: bool,
    planned: bool,
    evidence_present: bool,
    historical: bool,
    source_valid: bool,
) -> bool {
    state_valid && change_valid && (planned || evidence_present) && (!historical || source_valid)
}

/// DFA for the repository-qualified ID. States are start, product, slash,
/// capability, and rejected. Only the capability state accepts end of input.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        1 <= result <= 4,
        (result == 1) == ((state == 0 || state == 1) && ((97 <= byte <= 122) || (48 <= byte <= 57)) || state == 1 && byte == 45),
        (result == 2) == (state == 1 && byte == 47),
        (result == 3) == ((state == 2 || state == 3) && ((97 <= byte <= 122) || (48 <= byte <= 57)) || state == 3 && (byte == 45 || byte == 46 || byte == 95))
))]
pub fn id_step(state: u8, byte: u8) -> u8 {
    let alnum = (byte >= 97 && byte <= 122) || (byte >= 48 && byte <= 57);
    match state {
        0 if alnum => 1,
        1 if alnum => 1,
        1 if byte == 45 => 1,
        1 if byte == 47 => 2,
        2 if alnum => 3,
        3 if alnum => 3,
        3 if byte == 45 || byte == 46 || byte == 95 => 3,
        _ => 4,
    }
}

/// A Git object is selected only by a complete lowercase SHA-1 in this protocol.
#[cfg_attr(verus_keep_ghost, verus_spec(ok => ensures ok == (bytes.len() == 40
    && forall|i:int| 0 <= i < bytes.len() ==> (48 <= #[trigger] bytes@[i] <= 57 || 97 <= bytes@[i] <= 102))
))]
pub fn oid_bytes(bytes: &[u8]) -> bool {
    if bytes.len() != 40 {
        return false;
    }
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(invariant i <= bytes.len(),
        forall|j:int| 0 <= j < i ==> (48 <= #[trigger] bytes@[j] <= 57 || 97 <= bytes@[j] <= 102),
        decreases bytes.len() - i
    ))]
    while i < bytes.len() {
        let b = bytes[i];
        if !((48 <= b && b <= 57) || (97 <= b && b <= 102)) {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_spec(result => ensures result ==
    (required && has_source == historical && (!has_definition || admits_definition) && no_other_fields)
))]
pub fn delivery_shape(
    required: bool,
    has_source: bool,
    historical: bool,
    has_definition: bool,
    admits_definition: bool,
    no_other_fields: bool,
) -> bool {
    required
        && has_source == historical
        && (!has_definition || admits_definition)
        && no_other_fields
}

#[cfg_attr(verus_keep_ghost, verus_spec(result => ensures result == (present && !is_main && full_oid)))]
pub fn accepts_pin(present: bool, is_main: bool, full_oid: bool) -> bool {
    present && !is_main && full_oid
}

/// Advance a Kahn readiness counter; zero before consuming the edge is invalid.
#[cfg_attr(verus_keep_ghost, verus_spec(result => ensures
    (result.is_none() == (pending == 0)),
    result matches Some(n) ==> n as int == pending as int - 1
))]
pub fn consume_predecessor(pending: usize) -> Option<usize> {
    pending.checked_sub(1)
}

#[cfg_attr(verus_keep_ghost, verus_spec(result => ensures
    result == (ordered == vertices)
))]
pub fn covers_graph(ordered: usize, vertices: usize) -> bool {
    ordered == vertices
}

#[cfg_attr(verus_keep_ghost, verus_spec(result => ensures result == (method_ok && !already_defined)))]
pub fn new_definition(method_ok: bool, already_defined: bool) -> bool {
    method_ok && !already_defined
}

/// Certify that any consumer admitted to the prefix follows every producer.
/// A missing position means that the operation is blocked.
#[cfg_attr(verus_keep_ghost, verus_spec(valid =>
    ensures valid == (forall |i:int| 0 <= i < edges.len() ==>
        (#[trigger] edges@[i]).0 < positions.len() && edges@[i].1 < positions.len() &&
        (positions@[edges@[i].0 as int] < limit ==>
            positions@[edges@[i].1 as int] < positions@[edges@[i].0 as int]))
))]
pub fn valid_order(edges: &[(usize, usize)], positions: &[usize], limit: usize) -> bool {
    let mut i = 0usize;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant i <= edges.len(),
            forall |j:int| 0<=j<i ==> (#[trigger] edges@[j]).0 < positions.len() &&
               edges@[j].1 < positions.len() && (positions@[edges@[j].0 as int] < limit ==>
                positions@[edges@[j].1 as int] < positions@[edges@[j].0 as int]),
        decreases edges.len() - i
    ))]
    while i < edges.len() {
        let (consumer, producer) = edges[i];
        if consumer >= positions.len()
            || producer >= positions.len()
            || (positions[consumer] < limit && positions[producer] >= positions[consumer])
        {
            return false;
        }
        i += 1;
    }
    true
}

/// A cycle witness is a nonempty closed walk through actual edge indices.
#[cfg_attr(verus_keep_ghost, verus_spec(valid =>
    ensures valid ==> path.len()>0 && (forall|i:int| 0<=i<path.len() ==>
        (#[trigger] path@[i]) < edges.len() &&
        edges@[path@[i] as int].1 == edges@[path@[if i+1==path.len(){0int}else{i+1}] as int].0)
))]
pub fn valid_cycle(edges: &[(usize, usize)], path: &[usize]) -> bool {
    if path.is_empty() {
        return false;
    }
    let mut i = 0usize;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant i<=path.len(),path.len()>0,
            forall|j:int| 0<=j<i ==> (#[trigger] path@[j]) < edges.len() &&
                edges@[path@[j] as int].1 == edges@[path@[if j+1==path.len(){0int}else{j+1}] as int].0,
        decreases path.len()-i
    ))]
    while i < path.len() {
        let next = if i + 1 == path.len() { 0 } else { i + 1 };
        if path[i] >= edges.len()
            || path[next] >= edges.len()
            || edges[path[i]].1 != edges[path[next]].0
        {
            return false;
        }
        i += 1;
    }
    true
}
