#![cfg_attr(verus_keep_ghost, feature(proc_macro_hygiene))]
//! Decisions shared by native catalog validation and the graph queries.
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Only the host plan consumes the pinned endpoints and an optional report.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires fragments.len() == 0 ==> host.requires(()),
        fragments.len() != 0 ==> explicit.requires((fragments,)),
    ensures fragments.len() == 0 ==> host.ensures((), out),
        fragments.len() != 0 ==> explicit.ensures((fragments,), out)
))]
pub fn select_plan<T, R, H: FnOnce() -> R, F: FnOnce(&[T]) -> R>(
    fragments: &[T],
    host: H,
    explicit: F,
) -> R {
    if fragments.is_empty() {
        host()
    } else {
        explicit(fragments)
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(code =>
    ensures code == if status matches Some(s) && s@ == "blocked"@ { 1u8 } else { 0u8 }
))]
pub fn plan_exit(status: Option<&str>) -> u8 {
    match status {
        Some(s) if s == "blocked" => 1,
        _ => 0,
    }
}

pub enum QueryOutput<T> {
    Stdout(T),
    Stderr(T),
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == match query {
        Ok((value, status)) => (QueryOutput::Stdout(value), status),
        Err(reason) => (QueryOutput::Stderr(reason), 2u8),
    }
))]
pub fn query_output<T>(query: Result<(T, u8), T>) -> (QueryOutput<T>, u8) {
    match query {
        Ok((value, status)) => (QueryOutput::Stdout(value), status),
        Err(reason) => (QueryOutput::Stderr(reason), 2),
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(required =>
    ensures required == (candidates == 0 && hosts > 0)
))]
pub fn check_host_bindings(candidates: usize, hosts: usize) -> bool {
    candidates == 0 && hosts != 0
}

/// A host count includes the entry repository and is evidence of a complete check.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires present ==> inspect.requires(()),
    ensures !present ==> out == Ok::<Option<usize>, String>(None),
        present ==> match out {
            Ok(Some(count)) => inspect.ensures((), Ok(())) && count == providers + 1,
            Ok(None) => false,
            Err(reason) => inspect.ensures((), Err(reason))
                || (inspect.ensures((), Ok(())) && providers == usize::MAX
                    && reason@ == "binding host count overflow"@),
        }
))]
pub fn binding_hosts(
    present: bool,
    providers: usize,
    inspect: impl FnOnce() -> Result<(), String>,
) -> Result<Option<usize>, String> {
    if !present {
        return Ok(None);
    }
    inspect()?;
    if providers == usize::MAX {
        return Err("binding host count overflow".to_string());
    }
    Ok(Some(providers + 1))
}

/// Fragments can introduce cross-host edges, so they require all hosts.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires fragments == 0 && !(qualified matches Some((_, false))) ==> criterion.requires(()),
    ensures fragments != 0 ==> out.is_none(),
        fragments == 0 ==> match qualified {
            Some((owner, false)) => out == Some(owner),
            _ => criterion.ensures((), out),
        }
))]
pub fn registration_scope<'a>(
    fragments: usize,
    qualified: Option<(&'a str, bool)>,
    criterion: impl FnOnce() -> Option<&'a str>,
) -> Option<&'a str> {
    if fragments != 0 {
        return None;
    }
    if let Some((owner, false)) = qualified {
        return Some(owner);
    }
    criterion()
}

/// Inspect the completed command even when its stdin write failed.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires forall|t: T| wait == Ok::<(bool, T), E>((false, t)) ==> failure.requires((t,)),
    ensures match wait {
        Err(e) => out == Err::<T, E>(e),
        Ok((false, t)) => out matches Err(e) && failure.ensures((t,), e),
        Ok((true, t)) => match write {
            Ok(()) => out == Ok::<T, E>(t),
            Err(e) => out == Err::<T, E>(e),
        },
    }
))]
pub fn host_response<T, E>(
    write: Result<(), E>,
    wait: Result<(bool, T), E>,
    failure: impl FnOnce(T) -> E,
) -> Result<T, E> {
    let output = fixed_read(wait, failure)?;
    write?;
    Ok(output)
}

/// Only these four registered peers negotiate the bulk transport.
#[cfg_attr(verus_keep_ghost, verus_spec(limit =>
    ensures limit == if tool@ == "chrono-ci"@ && operation@ == "trace-run-v1"@ {
        Some(65_536u64)
    } else if (tool@ == "chrono-judge-registration"@ && operation@ == "criterion-bindings-v1"@)
        || (tool@ == "chrono-judge-routes"@ && operation@ == "plan-concepts-v1"@)
        || (tool@ == "chrono-judge-filemap"@ && operation@ == "endpoint-tests"@) {
        Some(268_435_456u64)
    } else {
        None::<u64>
    }
))]
pub fn request_limit(tool: &str, operation: &str) -> Option<u64> {
    if tool == "chrono-ci" && operation == "trace-run-v1" {
        Some(65_536)
    } else if (tool == "chrono-judge-registration" && operation == "criterion-bindings-v1")
        || (tool == "chrono-judge-routes" && operation == "plan-concepts-v1")
        || (tool == "chrono-judge-filemap" && operation == "endpoint-tests") {
        Some(268_435_456)
    } else {
        None
    }
}

/// Decode the response only when the process completed successfully.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires forall|x:X,b:Vec<u8>| exchange == Some(x) && result == Ok::<Vec<u8>,String>(b) ==> finish.requires((x,b)),
    ensures match (exchange,result) {
        (Some(x),Ok(b)) => finish.ensures((x,b),out),
        _ => out == result,
    }
))]
pub fn finish_query<X>(
    exchange: Option<X>,
    result: Result<Vec<u8>, String>,
    finish: impl FnOnce(X, Vec<u8>) -> Result<Vec<u8>, String>,
) -> Result<Vec<u8>, String> {
    match (exchange, result) {
        (Some(x), Ok(bytes)) => finish(x, bytes),
        (_, original) => original,
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures out == if separate { provider } else { default }
))]
pub fn provider_reader<'a>(separate: bool, provider: &'a str, default: &'a str) -> &'a str {
    if separate { provider } else { default }
}

pub enum TreeError {
    MissingMode,
    DuplicatePath,
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures match out {
        Err(TreeError::MissingMode) => mode.is_none(),
        Err(TreeError::DuplicatePath) => mode.is_some() && occupied,
        Ok(value) => !occupied && mode == Some(value),
    }
))]
pub fn tree_mode(mode: Option<&str>, occupied: bool) -> Result<&str, TreeError> {
    match mode {
        None => Err(TreeError::MissingMode),
        Some(_) if occupied => Err(TreeError::DuplicatePath),
        Some(value) => Ok(value),
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires forall|r: &T| base.is_none() && candidate.is_none() && report == Some(r)
        ==> read.requires((r,)),
    ensures match (base, candidate, report) {
        (Some(a), Some(b), None) => out == Ok::<(&str, &str), String>((a, b)),
        (None, None, Some(r)) => read.ensures((r,), out),
        _ => out matches Err(e) && e@ == "expected a report or both commits"@,
    }
))]
pub fn plan_endpoints<'a, T>(
    base: Option<&'a str>,
    candidate: Option<&'a str>,
    report: Option<&'a T>,
    read: impl FnOnce(&'a T) -> Result<(&'a str, &'a str), String>,
) -> Result<(&'a str, &'a str), String> {
    match (base, candidate, report) {
        (Some(a), Some(b), None) => Ok((a, b)),
        (None, None, Some(r)) => read(r),
        _ => Err("expected a report or both commits".to_string()),
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(ok =>
    ensures ok == (mode matches Some(m) && (m@ == "100644"@ || m@ == "100755"@))
))]
pub fn regular_blob(mode: Option<&str>) -> bool {
    let Some(mode) = mode else { return false };
    mode == "100644" || mode == "100755"
}

/// A rules file is sufficient, even when the optional binding list is unreadable.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires !rules ==> bindings.requires(()),
    ensures rules ==> out == Ok(true),
        !rules ==> bindings.ensures((), out)
))]
pub fn needs_rule_trace<E, F: FnOnce() -> Result<bool, E>>(
    rules: bool,
    bindings: F,
) -> Result<bool, E> {
    if rules { Ok(true) } else { bindings() }
}

#[cfg_attr(verus_keep_ghost, verus_spec(same =>
    ensures same == (path@ == key@ && owner@ == instance@)
))]
pub fn registered_source(path: &str, owner: &str, key: &str, instance: &str) -> bool {
    path == key && owner == instance
}

#[cfg_attr(verus_keep_ghost, verus_spec(attach =>
    ensures attach == (state matches Some(s) && s@ == "current"@)
))]
pub fn attach_rules(state: Option<&str>) -> bool {
    match state {
        Some(s) => s == "current",
        None => false,
    }
}

pub enum RuleBinding {
    Add,
    Reuse,
    Conflict,
}

#[cfg_attr(verus_keep_ghost, verus_spec(action =>
    ensures (action is Add) == bound.is_none(),
        (action is Reuse) == (bound matches Some(d) && d@ == selected@),
        (action is Conflict) == (bound matches Some(d) && d@ != selected@)
))]
pub fn rule_binding(bound: Option<&str>, selected: &str) -> RuleBinding {
    match bound {
        None => RuleBinding::Add,
        Some(d) if d == selected => RuleBinding::Reuse,
        Some(_) => RuleBinding::Conflict,
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(selected =>
    ensures selected == (owner.is_none() || (owner matches Some(id)
        && (product matches Some(name) && name@ == id@)))
))]
pub fn select_host(owner: Option<&str>, product: Option<&str>) -> bool {
    match (owner, product) {
        (None, _) => true,
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(accepted =>
    ensures accepted == (local_id && local_source &&
        (target matches Some((kind, rev)) && kind@ == "criterion"@ && rev@ == revision@) &&
        (origin matches Some((kind, rev)) && kind@ == "source"@ && rev@ == revision@))
))]
pub fn trace_endpoints(
    revision: &str,
    local_id: bool,
    local_source: bool,
    target: Option<(&str, &str)>,
    origin: Option<(&str, &str)>,
) -> bool {
    let (Some((to, to_rev)), Some((from, from_rev))) = (target, origin) else {
        return false;
    };
    local_id
        && local_source
        && to == "criterion"
        && from == "source"
        && to_rev == revision
        && from_rev == revision
}

#[cfg_attr(verus_keep_ghost, verus_spec(complete =>
    ensures complete == (repositories == 0 && criteria == 0)
))]
pub fn bindings_complete(repositories: usize, criteria: usize) -> bool {
    repositories == 0 && criteria == 0
}

/// Only an omitted index field may select the default reader.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        (result == Some(false)) == !explicit,
        (result == Some(true)) == (explicit && recognized),
        result.is_none() == (explicit && !recognized)
))]
pub fn separate_provider_reader(explicit: bool, recognized: bool) -> Option<bool> {
    if !explicit {
        Some(false)
    } else if recognized {
        Some(true)
    } else {
        None
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(accepted =>
    ensures accepted == (pinned && (locale@ == "en"@ || locale@ == "zh-CN"@))
))]
pub fn host_locale(pinned: bool, locale: &str) -> bool {
    pinned && (locale == "en" || locale == "zh-CN")
}

pub enum CatalogSource<'a, T> {
    Candidate(&'a T),
    Entry,
    Pinned(&'a str),
}

#[cfg_attr(verus_keep_ghost, verus_spec(source =>
    ensures source == match candidate {
        Some(path) => Some(CatalogSource::Candidate(path)),
        None => if entry {
            Some(CatalogSource::Entry)
        } else {
            match pin {
                Some(oid) => Some(CatalogSource::Pinned(oid)),
                None => None,
            }
        },
    }
))]
pub fn catalog_source<'a, T>(
    entry: bool,
    candidate: Option<&'a T>,
    pin: Option<&'a str>,
) -> Option<CatalogSource<'a, T>> {
    if let Some(path) = candidate {
        return Some(CatalogSource::Candidate(path));
    }
    if entry {
        return Some(CatalogSource::Entry);
    }
    match pin {
        Some(oid) => Some(CatalogSource::Pinned(oid)),
        None => None,
    }
}

/// A cache hit cannot depend on a second read of a moving endpoint.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires !loaded ==> read.requires(()),
    ensures if loaded { out == Ok::<Option<T>, E>(None) }
        else { match out {
            Ok(Some(doc)) => read.ensures((), Ok::<T, E>(doc)),
            Ok(None) => false,
            Err(e) => read.ensures((), Err::<T, E>(e)),
        } }
))]
pub fn missing_catalog<T, E>(
    loaded: bool,
    read: impl FnOnce() -> Result<T, E>,
) -> Result<Option<T>, E> {
    if loaded {
        return Ok(None);
    }
    Ok(Some(read()?))
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires forall|i: int| 0 <= i < rows.len() ==> matches.requires((&rows@[i],)),
    ensures match out {
        Some(row) => exists|i: int| 0 <= i < rows.len() && *row == rows@[i]
            && #[trigger] matches.ensures((&rows@[i],), true)
            && forall|j: int| 0 <= j < i ==> matches.ensures((&rows@[j],), false),
        None => forall|i: int| 0 <= i < rows.len() ==> matches.ensures((&rows@[i],), false),
    }
))]
pub fn first_matching<T>(rows: &[T], matches: impl Fn(&T) -> bool) -> Option<&T> {
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant i <= rows.len(),
            forall|j: int| 0 <= j < rows.len() ==> matches.requires((&rows@[j],)),
            forall|j: int| 0 <= j < i ==> matches.ensures((&rows@[j],), false),
        decreases rows.len() - i
    ))]
    while i < rows.len() {
        if matches(&rows[i]) {
            return Some(&rows[i]);
        }
        i += 1;
    }
    None
}

pub enum FragmentEdge {
    Unpinned,
    Foreign,
    Owned,
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures
        (out == FragmentEdge::Unpinned) == (!from_fixed || !to_fixed),
        (out == FragmentEdge::Foreign) == (from_fixed && to_fixed && !from_owner && !to_owner),
        (out == FragmentEdge::Owned) == (from_fixed && to_fixed && (from_owner || to_owner))
))]
pub fn fragment_edge(
    from_fixed: bool,
    to_fixed: bool,
    from_owner: bool,
    to_owner: bool,
) -> FragmentEdge {
    if !from_fixed || !to_fixed {
        FragmentEdge::Unpinned
    } else if from_owner || to_owner {
        FragmentEdge::Owned
    } else {
        FragmentEdge::Foreign
    }
}

/// An observed host may only attach to its own immutable source and revision.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (same_owner && same_revision && same_catalog && same_selection && same_guide)
))]
pub fn admits_host(
    same_owner: bool,
    same_revision: bool,
    same_catalog: bool,
    same_selection: bool,
    same_guide: bool,
) -> bool {
    same_owner && same_revision && same_catalog && same_selection && same_guide
}

/// Rules require a receiver grant. Never retry a rejected rule as a caller table.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires rules ==> joint.requires(()), !rules ==> table.requires(()),
    ensures if rules { joint.ensures((), out) } else { table.ensures((), out) }
))]
pub fn select_case<T>(rules: bool, joint: impl FnOnce() -> T, table: impl FnOnce() -> T) -> T {
    if rules { joint() } else { table() }
}

pub enum EntryError<'a> {
    Empty,
    Duplicate(&'a str),
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires match raw {
        Some((value, trimmed)) => trimmed@.len() > 0 ==> insert.requires((value,)),
        None => true,
    },
    ensures match raw {
        None => out == Err(EntryError::Empty),
        Some((value, trimmed)) => if trimmed@.len() == 0 { out == Err(EntryError::Empty) }
            else {
                (insert.ensures((value,), true) && out == Ok(value)) ||
                (insert.ensures((value,), false) && out == Err(EntryError::Duplicate(value)))
            },
    }
))]
pub fn decision_entry<'a>(
    raw: Option<(&'a str, &str)>,
    insert: impl FnOnce(&'a str) -> bool,
) -> Result<&'a str, EntryError<'a>> {
    let Some((value, trimmed)) = raw else { return Err(EntryError::Empty) };
    if trimmed.is_empty() {
        return Err(EntryError::Empty);
    }
    if !insert(value) {
        return Err(EntryError::Duplicate(value));
    }
    Ok(value)
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (purpose && subject && digest && owner && reusable && direct)
))]
pub fn scope_authorized(
    purpose: bool,
    subject: bool,
    digest: bool,
    owner: bool,
    reusable: bool,
    direct: bool,
) -> bool {
    purpose && subject && digest && owner && reusable && direct
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (comparable && same_work && remaining > 0)
))]
pub fn usable_window(comparable: bool, same_work: bool, remaining: u64) -> bool {
    comparable && same_work && remaining > 0
}

/// Missing or malformed risk cannot authorize even an unbounded action.
#[cfg_attr(verus_keep_ghost, verus_spec(allowed =>
    ensures allowed == (risk.is_some() && risk.unwrap() <= limit)
))]
pub fn risk_allowed(risk: Option<u64>, limit: u64) -> bool {
    match risk {
        Some(value) => value <= limit,
        None => false,
    }
}

pub enum Premise {
    Fixed(bool),
    Vary,
    Hold,
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        (result == Premise::Fixed(true)) == (supported && reusable),
        (result == Premise::Fixed(false)) == (!(supported && reusable) && refuted),
        (result is Vary) == (!(supported && reusable) && !refuted && unknown),
        (result is Hold) == (!(supported && reusable) && !refuted && !unknown)
))]
pub fn premise(supported: bool, reusable: bool, refuted: bool, unknown: bool) -> Premise {
    if supported && reusable {
        Premise::Fixed(true)
    } else if refuted {
        Premise::Fixed(false)
    } else if unknown {
        Premise::Vary
    } else {
        Premise::Hold
    }
}

/// Up to 16 unknowns give at most 65,536 assignments, including the empty one.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result.is_some() == (axes <= 16),
        result matches Some(n) ==> n == (1usize << axes)
))]
pub fn joint_count(axes: usize) -> Option<usize> {
    if axes <= 16 {
        Some(1usize << axes)
    } else {
        None
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (axis < 16 && (mask & (1usize << axis)) != 0)
))]
pub fn assignment_bit(mask: usize, axis: usize) -> bool {
    axis < 16 && (mask & (1usize << axis)) != 0
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (cost.is_some() && cost.unwrap() > 0 && sources.len() > 0
        && forall|i:int| 0 <= i < sources.len() ==> #[trigger] sources@[i])
))]
pub fn measured_cost(cost: Option<u64>, sources: &[bool]) -> bool {
    match cost {
        Some(value) => value > 0 && path_ready(sources),
        None => false,
    }
}

// Slots refer to the decoded fixed facts and the current joint assignment.
#[cfg(verus_keep_ghost)]
verus! {
    pub open spec fn matches_rule(rule: Seq<(usize, bool)>, facts: Seq<bool>) -> bool {
        forall|j: int| 0 <= j < rule.len() ==> (#[trigger] rule[j]).0 < facts.len()
            && facts[rule[j].0 as int] == rule[j].1
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(ok =>
    ensures ok == matches_rule(rule@, facts@)
))]
fn rule_matches(rule: &[(usize, bool)], facts: &[bool]) -> bool {
    let mut j = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant j <= rule.len(),
            forall|i:int| 0 <= i < j ==> (#[trigger] rule@[i]).0 < facts.len()
                && facts@[rule@[i].0 as int] == rule@[i].1,
        decreases rule.len() - j
    ))]
    while j < rule.len() {
        let (slot, wanted) = rule[j];
        if slot >= facts.len() || facts[slot] != wanted {
            return false;
        }
        j += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        result matches Some(k) ==> k < rules.len() && matches_rule(rules@[k as int]@, facts@)
            && (forall|j:int| 0 <= j < k ==> !matches_rule(#[trigger] rules@[j]@, facts@)),
        result.is_none() ==> forall|j:int| 0 <= j < rules.len() ==> !matches_rule(#[trigger] rules@[j]@, facts@)
))]
pub fn first_rule(rules: &[Vec<(usize, bool)>], facts: &[bool]) -> Option<usize> {
    let mut k = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant k <= rules.len(),
            forall|j:int| 0 <= j < k ==> !matches_rule(#[trigger] rules@[j]@, facts@),
        decreases rules.len() - k
    ))]
    while k < rules.len() {
        if rule_matches(&rules[k], facts) {
            return Some(k);
        }
        k += 1;
    }
    None
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (comparable && same_work && remaining > 0 && cost > 0 && cost <= remaining)
))]
pub fn affordable(comparable: bool, same_work: bool, remaining: u64, cost: u64) -> bool {
    usable_window(comparable, same_work, remaining) && cost > 0 && cost <= remaining
}

/// Keep the first witness for diagnostics until a cheaper positive observation exists.
#[cfg_attr(verus_keep_ghost, verus_spec(replace =>
    ensures replace == match best {
        None => true,
        Some(previous) => (candidate matches Some(cost) && cost > 0 &&
            (previous.is_none() || previous == Some(0u64) || cost < previous.unwrap())),
    }
))]
pub fn prefer_witness(best: Option<Option<u64>>, candidate: Option<u64>) -> bool {
    match (best, candidate) {
        (None, _) => true,
        (_, None | Some(0)) => false,
        (Some(None), Some(_)) => true,
        (Some(Some(previous)), Some(cost)) => previous == 0 || cost < previous,
    }
}

/// Index zero denotes no admissible action. Every declared outcome must agree.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (covered && choices.len() == expected && choices.len() > 0 && choices@[0] != 0 &&
        forall|j:int| 0 <= j < choices.len() ==> #[trigger] choices@[j] == choices@[0])
))]
pub fn can_stop(covered: bool, expected: usize, choices: &[usize]) -> bool {
    if !covered || choices.len() != expected || choices.is_empty() || choices[0] == 0 {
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

pub enum TableDecision {
    Incomplete,
    Unusable,
    Stop,
    Compare,
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures
        (out is Incomplete) == (!closed || expected != choices.len()),
        (out is Unusable) == (closed && expected == choices.len() &&
            (!comparable || !same_work || budget == 0)),
        (out is Stop) == (closed && expected == choices.len() && comparable && same_work &&
            budget > 0 && choices.len() > 0 && choices@[0] != 0 &&
            forall|j:int| 0 <= j < choices.len() ==> #[trigger] choices@[j] == choices@[0]),
        (out is Compare) == (closed && expected == choices.len() && comparable && same_work &&
            budget > 0 && (choices.len() == 0 || choices@[0] == 0 ||
            exists|j:int| 0 <= j < choices.len() && #[trigger] choices@[j] != choices@[0])),
))]
pub fn table_decision(
    closed: bool,
    expected: usize,
    choices: &[usize],
    comparable: bool,
    same_work: bool,
    budget: u64,
) -> TableDecision {
    if !closed || expected != choices.len() {
        return TableDecision::Incomplete;
    }
    if !usable_window(comparable, same_work, budget) {
        return TableDecision::Unusable;
    }
    if can_stop(closed, expected, choices) {
        return TableDecision::Stop;
    }
    TableDecision::Compare
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures
        out.is_some() == (comparable && same_work && cost > 0 && cost <= budget),
        out matches Some(balance) ==> balance + cost == budget,
))]
pub fn acquisition_balance(
    comparable: bool,
    same_work: bool,
    budget: u64,
    cost: u64,
) -> Option<u64> {
    if affordable(comparable, same_work, budget, cost) {
        Some(budget - cost)
    } else {
        None
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(valid =>
    ensures valid == (raw@.len() > 0 && raw@ == trimmed@)
))]
pub fn receipt_name(raw: &str, trimmed: &str) -> bool {
    !raw.is_empty() && raw == trimmed
}

#[cfg_attr(verus_keep_ghost, verus_spec(valid =>
    ensures valid == (object && revision && purpose)
))]
pub fn receipt_scope(object: bool, revision: bool, purpose: bool) -> bool {
    object && revision && purpose
}

/// Only the resolved member of this collection may reach the reader.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires !normal ==> invalid.requires(()),
        normal ==> resolve.requires(()),
        forall|p: P| resolve.ensures((), Ok::<(P, bool), String>((p, true))) ==> read.requires((p,)),
    ensures if !normal {
        out matches Err(e) && invalid.ensures((), e)
    } else {
        (out matches Err(e) && resolve.ensures((), Err::<(P, bool), String>(e))) ||
        exists|p: P, inside: bool| #[trigger] resolve.ensures((), Ok::<(P, bool), String>((p, inside))) &&
            (if inside { read.ensures((p,), out) } else {
                out matches Err(e) && e@ == "archive path escapes collection"@
            })
    }
))]
pub fn read_member<P, T>(
    normal: bool,
    invalid: impl FnOnce() -> String,
    resolve: impl FnOnce() -> Result<(P, bool), String>,
    read: impl FnOnce(P) -> Result<T, String>,
) -> Result<T, String> {
    if !normal {
        return Err(invalid());
    }
    let (path, inside) = resolve()?;
    if !inside {
        return Err("archive path escapes collection".to_string());
    }
    read(path)
}

pub enum Observation {
    Support,
    Objection,
    Correction,
    Unavailable,
    InvalidKind,
}

#[cfg_attr(verus_keep_ghost, verus_spec(valid =>
    ensures valid == (issued < expires)
))]
pub fn valid_interval(issued: u64, expires: u64) -> bool {
    issued < expires
}

/// Once admitted, an objection survives expiry, withdrawal and loss of access.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        (result is InvalidKind) == !(kind@ == "supports"@ || kind@ == "corrects"@ || kind@ == "refutes"@),
        (result is Objection) == (kind@ == "refutes"@ && authority && scope && issued <= at),
        (result is Support) == (kind@ == "supports"@ && authority && scope &&
            issued <= at && at < expires && readable && !withdrawn),
        (result is Correction) == (kind@ == "corrects"@ && authority && scope &&
            issued <= at && at < expires && readable && !withdrawn)
))]
pub fn observation(
    kind: &str,
    authority: bool,
    scope: bool,
    issued: u64,
    expires: u64,
    at: u64,
    readable: bool,
    withdrawn: bool,
) -> Observation {
    if kind != "supports" && kind != "corrects" && kind != "refutes" {
        Observation::InvalidKind
    } else if !authority || !scope || issued > at {
        Observation::Unavailable
    } else if kind == "refutes" {
        Observation::Objection
    } else if at >= expires || !readable || withdrawn {
        Observation::Unavailable
    } else if kind == "corrects" {
        Observation::Correction
    } else {
        Observation::Support
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (supported && !opposed)
))]
pub fn may_reuse(supported: bool, opposed: bool) -> bool {
    supported && !opposed
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (refutation && same_claim && same_source && same_scope &&
        (original matches Some(time) && time < issued))
))]
pub fn bound_correction(
    refutation: bool,
    same_claim: bool,
    same_source: bool,
    same_scope: bool,
    original: Option<u64>,
    issued: u64,
) -> bool {
    let Some(time) = original else { return false };
    refutation && same_claim && same_source && same_scope && time < issued
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires receipts_same ==> compare.requires(()),
    ensures !receipts_same ==> !result,
        receipts_same ==> compare.ensures((), result)
))]
pub fn reuse_evaluation<F: FnOnce() -> bool>(receipts_same: bool, compare: F) -> bool {
    receipts_same && compare()
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        result.1 == ((direct || derived) && !opposed),
        result.0@ == if direct || derived {
            if opposed { "conflict"@ } else { "supported"@ }
        } else if opposed { "refuted"@ } else { "unknown"@ }
))]
pub fn claim_status(direct: bool, derived: bool, opposed: bool) -> (&'static str, bool) {
    let support = direct || derived;
    let status = match (support, opposed) {
        (false, false) => "unknown",
        (true, false) => "supported",
        (true, true) => "conflict",
        (false, true) => "refuted",
    };
    (status, may_reuse(support, opposed))
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (0 < producer && producer <= latest && latest <= collection)
))]
pub fn trace_order(producer: u64, latest: u64, collection: u64) -> bool {
    producer > 0 && producer <= latest && latest <= collection
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (schema && repository && run && attempt)
))]
pub fn run_identity(schema: bool, repository: bool, run: bool, attempt: bool) -> bool {
    schema && repository && run && attempt
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == match found {
        None => Err("missing"),
        Some(row) => if another { Err("duplicate") } else { Ok(row) },
    }
))]
pub fn unique_report<T>(found: Option<T>, another: bool) -> Result<T, &'static str> {
    let Some(row) = found else {
        return Err("missing");
    };
    if another { Err("duplicate") } else { Ok(row) }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        result.is_ok() == (run > 0 && matches && (!extended ||
            ((latest matches Some(n) && n >= producer) && artifact && digest))),
        result.is_ok() ==> match latest {
            Some(n) => result == Ok(Some(n > producer)),
            None => result == Ok(None),
        },
        (run == 0 || !matches) ==> result == Err("wrong run in gather units")
))]
pub fn producer_attempt(
    run: u64,
    matches: bool,
    producer: u64,
    latest: Option<u64>,
    extended: bool,
    artifact: bool,
    digest: bool,
) -> Result<Option<bool>, &'static str> {
    if run == 0 || !matches {
        return Err("wrong run in gather units");
    }
    let reused = match latest {
        Some(n) => Some(n > producer),
        None => None,
    };
    if extended
        && (!artifact
            || !digest
            || match latest {
                Some(n) => n < producer,
                None => true,
            })
    {
        return Err("producer attempt, artifact or digest mismatch");
    }
    Ok(reused)
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        result.is_some() == ((producer matches Some(a) && a <= collection)
            && (latest matches Some(n) ==> n <= collection)),
        result.is_some() ==> (result == Some(producer.unwrap() < collection))
))]
pub fn earlier_report(producer: Option<u64>, latest: Option<u64>, collection: u64) -> Option<bool> {
    let Some(a) = producer else { return None };
    if a > collection {
        return None;
    }
    if let Some(n) = latest {
        if n > collection {
            return None;
        }
    }
    Some(a < collection)
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (operation && (!present || same))
))]
pub fn operation_receipt(operation: bool, present: bool, same: bool) -> bool {
    operation && (!present || same)
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (schema && repository && oid && candidate && gathered && base)
))]
pub fn gathered_archive(
    schema: bool,
    repository: bool,
    oid: bool,
    candidate: bool,
    gathered: bool,
    base: bool,
) -> bool {
    schema && repository && oid && candidate && gathered && base
}

/// A digest conflict takes precedence over malformed or unsupported JSON.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires matches_digest ==> decode.requires(()),
    ensures if !matches_digest {
        out matches Err(e) && e@ == "manifest.json SHA-256 conflicts with gather.json"@
    } else {
        (out matches Err(e) && decode.ensures((), Err::<(T, bool, bool), String>(e))) ||
        exists|value: T, ci: bool, full: bool|
            #[trigger] decode.ensures((), Ok::<(T, bool, bool), String>((value, ci, full))) &&
            (if ci || full { out == Ok::<T, String>(value) } else {
                out matches Err(e) && e@ == "unsupported collection manifest"@
            })
    }
))]
pub fn collection_manifest<T>(
    matches_digest: bool,
    decode: impl FnOnce() -> Result<(T, bool, bool), String>,
) -> Result<T, String> {
    if !matches_digest {
        return Err("manifest.json SHA-256 conflicts with gather.json".to_string());
    }
    let (value, ci, full) = decode()?;
    if !ci && !full {
        return Err("unsupported collection manifest".to_string());
    }
    Ok(value)
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires forall|p: T| relative == Some((p, false)) ==> mismatch.requires((p,)),
    ensures match relative {
        None => out matches Err(e) && e@ == "report not in manifest directory"@,
        Some((path, bound)) => if bound { out == Ok::<T, String>(path) } else {
            out matches Err(e) && mismatch.ensures((path,), e)
        },
    }
))]
pub fn collection_path<T>(
    relative: Option<(T, bool)>,
    mismatch: impl FnOnce(T) -> String,
) -> Result<T, String> {
    match relative {
        None => Err("report not in manifest directory".to_string()),
        Some((path, true)) => Ok(path),
        Some((path, false)) => Err(mismatch(path)),
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (unit_base && unit_head && collect_base && collect_head)
))]
pub fn archive_revisions(
    unit_base: bool,
    unit_head: bool,
    collect_base: bool,
    collect_head: bool,
) -> bool {
    unit_base && unit_head && collect_base && collect_head
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (unit && production && collection && manifest && runner && judge)
))]
pub fn archive_scope(
    unit: bool,
    production: bool,
    collection: bool,
    manifest: bool,
    runner: bool,
    judge: bool,
) -> bool {
    unit && production && collection && manifest && runner && judge
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (unique && unit && job &&
        (attempt matches Some(a) && 0 < a <= collection))
))]
pub fn producer_identity(
    unique: bool,
    unit: bool,
    job: bool,
    attempt: Option<u64>,
    collection: u64,
) -> bool {
    let Some(a) = attempt else { return false };
    unique && unit && job && a != 0 && a <= collection
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (!requested || first || second)
))]
pub fn trace_input(requested: bool, first: bool, second: bool) -> bool {
    !requested || first || second
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == ((unit || input) && (!filter_failure || (named && !passed)))
))]
pub fn selected_operation(
    unit: bool,
    input: bool,
    filter_failure: bool,
    named: bool,
    passed: bool,
) -> bool {
    (unit || input) && (!filter_failure || (named && !passed))
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (unique && row && pointer)
))]
pub fn standalone_failure(unique: bool, row: bool, pointer: bool) -> bool {
    unique && row && pointer
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires (!input && failure) ==> check.requires(()),
    ensures
        input ==> !result,
        !input && !failure ==> result,
        !input && failure ==> check.ensures((), result)
))]
pub fn without_operation<F: FnOnce() -> bool>(input: bool, failure: bool, check: F) -> bool {
    !input && (!failure || check())
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (attempt && !unit && digest && request && job && !collection && !manifest && empty)
))]
pub fn standalone_identity(
    attempt: bool,
    unit: bool,
    digest: bool,
    request: bool,
    job: bool,
    collection: bool,
    manifest: bool,
    empty: bool,
) -> bool {
    attempt && !unit && digest && request && job && !collection && !manifest && empty
}

pub enum Origin {
    Trace,
    Adoption,
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        (result == Some(Origin::Trace)) == (source@ == "trace"@),
        (result == Some(Origin::Adoption)) == (source@ == "adoption"@),
        result.is_none() == (source@ != "trace"@ && source@ != "adoption"@)
))]
pub fn origin(source: &str) -> Option<Origin> {
    if source == "trace" {
        Some(Origin::Trace)
    } else if source == "adoption" {
        Some(Origin::Adoption)
    } else {
        None
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (requested && reported && repository && run && attempt && unit && !archive)
))]
pub fn live_trace(
    requested: bool,
    reported: bool,
    repository: bool,
    run: bool,
    attempt: bool,
    unit: bool,
    archive: bool,
) -> bool {
    requested && reported && repository && run && attempt && unit && !archive
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (requested && reported && asset && digest)
))]
pub fn adoption_identity(requested: bool, reported: bool, asset: bool, digest: bool) -> bool {
    requested && reported && asset && digest
}

/// Unbound observations stay unreadable, including a mismatch on another subject.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        result.0 == (identity && requested && reported &&
            ((reader is Trace && state@ == "conflict"@) ||
             (reader is Adoption && state@ == "mismatch"@))),
        result.1 == (result.0 || (identity && requested && reported &&
            ((reader is Trace && state@ == "observed"@) ||
             (reader is Adoption && state@ == "adopted"@))))
))]
pub fn original_verdict(
    reader: Origin,
    state: &str,
    identity: bool,
    requested: bool,
    reported: bool,
) -> (bool, bool) {
    if !identity || !requested || !reported {
        return (false, false);
    }
    let (negative, positive) = match reader {
        Origin::Trace => (state == "conflict", state == "observed"),
        Origin::Adoption => (state == "mismatch", state == "adopted"),
    };
    (negative, negative || positive)
}

/// A retained row cannot speak for a live reader. Unknown sources go through
/// the receiver's ordinary source and scope checks.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures out == match source {
        None => true,
        Some(name) => name@ != "trace"@ && name@ != "adoption"@,
    }
))]
pub fn retained_source(source: Option<&str>) -> bool {
    match source {
        None => true,
        Some(name) => origin(name).is_none(),
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (id@.len() > 0 && !taken)
))]
pub fn fresh_origin(id: &str, taken: bool) -> bool {
    !id.is_empty() && !taken
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        result.is_none() == (since > at),
        (result == Some(true)) == (since < at || (since == at && withdrawn)),
        (result == Some(false)) == (since == at && !withdrawn)
))]
pub fn reassess(since: u64, at: u64, withdrawn: bool) -> Option<bool> {
    if since > at {
        None
    } else {
        Some(since != at || withdrawn)
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (count == 1 && !gap)
))]
pub fn trace_registered(count: usize, gap: bool) -> bool {
    count == 1 && !gap
}

#[cfg_attr(verus_keep_ghost, verus_spec(direction =>
    ensures
        (direction@ == "input-to-condition"@) == input,
        (direction@ == "failure-to-condition"@) == (!input && failure),
        (direction@ == "condition-to-input"@) == (!input && !failure && criterion),
        (direction@ == "run-to-condition"@) == (!input && !failure && !criterion)
))]
pub fn trace_direction(input: bool, failure: bool, criterion: bool) -> &'static str {
    if input {
        "input-to-condition"
    } else if failure {
        "failure-to-condition"
    } else if criterion {
        "condition-to-input"
    } else {
        "run-to-condition"
    }
}

/// Only resolved traces support candidate and producer inspection.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        (result == Ok::<bool, &str>(true)) == (status@ == "resolved"@),
        (result == Ok::<bool, &str>(false)) ==
            (status@ == "transport"@ || status@ == "conflict"@ || status@ == "missing"@),
        result matches Err(reason) ==> reason@ == "unsupported CI trace state"@
))]
pub fn resolved_trace(status: &str) -> Result<bool, &'static str> {
    if status == "resolved" {
        Ok(true)
    } else if status == "transport" || status == "conflict" || status == "missing" {
        Ok(false)
    } else {
        Err("unsupported CI trace state")
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures match candidate {
        None => out matches Err(e) && e@ == "missing candidate identity"@,
        Some(id) => if requested matches Some(wanted) && wanted@ != id@ {
            out matches Err(e) && e@ == "wrong candidate"@
        } else {
            out == Ok::<(), &str>(())
        },
    }
))]
pub fn trace_candidate(candidate: Option<&str>, requested: Option<&str>) -> Result<(), &'static str> {
    let Some(id) = candidate else {
        return Err("missing candidate identity");
    };
    if let Some(wanted) = requested {
        if wanted != id {
            return Err("wrong candidate");
        }
    }
    Ok(())
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        result.is_none() == (original@ =~= copy@),
        result matches Some(i) ==> i <= original.len() && i <= copy.len()
            && (forall|j:int| 0 <= j < i ==> #[trigger] original@[j] == copy@[j])
            && (if i < original.len() && i < copy.len() {
                original@[i as int] != copy@[i as int]
            } else { original.len() != copy.len() })
))]
pub fn first_difference(original: &[u8], copy: &[u8]) -> Option<usize> {
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant i <= original.len(), i <= copy.len(),
            forall|j:int| 0 <= j < i ==> #[trigger] original@[j] == copy@[j],
        decreases original.len() - i
    ))]
    while i < original.len() && i < copy.len() {
        if original[i] != copy[i] {
            return Some(i);
        }
        i += 1;
    }
    if original.len() == copy.len() {
        None
    } else {
        Some(i)
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(state =>
    ensures
        (state@ == "equal"@) == (first.is_none() && published),
        (state@ == "conflict"@) == (first.is_some() || !published)
))]
pub fn archive_state(first: Option<usize>, published: bool) -> &'static str {
    if first.is_none() && published {
        "equal"
    } else {
        "conflict"
    }
}

pub enum TraceSource {
    ArchiveMatch,
    ArchiveConflict,
    Live(TraceContract),
}

pub enum TraceContract {
    Attempts,
    Process,
    Bytes,
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        (result == Ok(TraceSource::ArchiveMatch)) ==
            (contract@ == "report-bytes/v1"@ && archive && state@ == "equal"@),
        (result == Ok(TraceSource::ArchiveConflict)) ==
            (contract@ == "report-bytes/v1"@ && archive && state@ == "conflict"@),
        (result == Ok(TraceSource::Live(TraceContract::Attempts))) ==
            (!archive && resolved && !standalone && contract@ == "attempts/v1"@),
        (result == Ok(TraceSource::Live(TraceContract::Bytes))) ==
            (!archive && resolved && !standalone && contract@ == "report-bytes/v1"@),
        (result == Ok(TraceSource::Live(TraceContract::Process))) ==
            (!archive && resolved && contract@ == "process/v1"@)
))]
pub fn trace_source(
    contract: &str,
    archive: bool,
    state: &str,
    resolved: bool,
    standalone: bool,
) -> Result<TraceSource, &'static str> {
    let bytes = contract == "report-bytes/v1";
    let process = contract == "process/v1";
    if !bytes && !process && contract != "attempts/v1" {
        return Err("unsupported evidence contract");
    }
    if archive {
        return if bytes && state == "equal" {
            Ok(TraceSource::ArchiveMatch)
        } else if bytes && state == "conflict" {
            Ok(TraceSource::ArchiveConflict)
        } else {
            Err("archive does not establish this observation")
        };
    }
    if !resolved {
        Err("see trace.diagnostics")
    } else if process {
        Ok(TraceSource::Live(TraceContract::Process))
    } else if standalone {
        Err("standalone report has no collection")
    } else if bytes {
        Ok(TraceSource::Live(TraceContract::Bytes))
    } else {
        Ok(TraceSource::Live(TraceContract::Attempts))
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (observed && operation && declared && (code || signal || failure))
))]
pub fn terminal_process(
    observed: bool,
    operation: bool,
    declared: bool,
    code: bool,
    signal: bool,
    failure: bool,
) -> bool {
    observed && operation && declared && (code || signal || failure)
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        (result == Some(false)) == (equal == Some(false) || (original && !same)),
        (result == Some(true)) == (equal == Some(true) && published && same)
))]
pub fn independent_report(
    equal: Option<bool>,
    original: bool,
    published: bool,
    same: bool,
) -> Option<bool> {
    if equal == Some(false) || (original && !same) {
        Some(false)
    } else if equal == Some(true) && published && same {
        Some(true)
    } else {
        None
    }
}

/// Join every reader. Preserve the earliest failure in the registered batch.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures match prior {
        Err(e) => out == Err::<Vec<T>, E>(e),
        Ok(rows) => match next {
            Err(e) => out == Err::<Vec<T>, E>(e),
            Ok(row) => out matches Ok(all) && all@ == rows@.push(row),
        },
    }
))]
pub fn catalog_batch<T, E>(
    prior: Result<Vec<T>, E>,
    next: Result<T, E>,
) -> Result<Vec<T>, E> {
    let mut rows = prior?;
    rows.push(next?);
    Ok(rows)
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires forall|t: T| attempt == Ok::<(bool, T), E>((false, t)) ==> failure.requires((t,)),
    ensures match attempt {
        Err(e) => out == Err::<T, E>(e),
        Ok((success, t)) => if success { out == Ok::<T, E>(t) }
            else { out matches Err(e) && failure.ensures((t,), e) },
    }
))]
pub fn fixed_read<T, E>(
    attempt: Result<(bool, T), E>,
    failure: impl FnOnce(T) -> E,
) -> Result<T, E> {
    let (success, output) = attempt?;
    if !success {
        return Err(failure(output));
    }
    Ok(output)
}

#[cfg_attr(verus_keep_ghost, verus_spec(valid =>
    requires https && !delimiter ==> has_host.requires(()),
    ensures if https && !delimiter { has_host.ensures((), valid) } else { !valid }
))]
pub fn evidence_url(https: bool, delimiter: bool, has_host: impl FnOnce() -> bool) -> bool {
    https && !delimiter && has_host()
}

#[cfg_attr(verus_keep_ghost, verus_spec(valid =>
    ensures valid == (scalar || (strings && content))
))]
pub fn historical_text(scalar: bool, strings: bool, content: bool) -> bool {
    scalar || (strings && content)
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

/// Keep the queried node as an edge endpoint, but omit it from the related list.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        result.is_some() == (forall|j:int| 0 <= j < deps.len() ==> #[trigger] deps@[j] < visited.len()),
        result matches Some((mark, related)) ==> {
            &&& mark == (needs || target || exists|j:int| 0 <= j < deps.len()
                && #[trigger] deps@[j] < visited.len() && visited@[deps@[j] as int])
            &&& related == (mark && !target)
        }
))]
pub fn query_node(
    needs: bool,
    target: bool,
    deps: &[usize],
    visited: &[bool],
) -> Option<(bool, bool)> {
    let mark = impacted(needs || target, deps, visited)?;
    Some((mark, mark && !target))
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result@ == (if reached { dependencies@ } else { Seq::empty() })
))]
pub fn query_edges<T>(reached: bool, dependencies: &[T]) -> &[T] {
    if reached { dependencies } else { &[] }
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

#[cfg(verus_keep_ghost)]
verus! {
    pub open spec fn id_prefix(bytes: Seq<u8>, n: nat) -> u8
        decreases n
    {
        if n == 0 { 0 }
        else {
            let prior = id_prefix(bytes, (n - 1) as nat);
            let b = bytes[n - 1];
            let alnum = 97 <= b <= 122 || 48 <= b <= 57;
            if (prior == 0 || prior == 1) && alnum || prior == 1 && b == 45 { 1 }
            else if prior == 1 && b == 47 { 2 }
            else if (prior == 2 || prior == 3) && alnum
                || prior == 3 && (b == 45 || b == 46 || b == 95) { 3 }
            else { 4 }
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(valid =>
    ensures valid == (id_prefix(bytes@, bytes.len() as nat) == if qualified { 3u8 } else { 1u8 })
))]
pub fn valid_id(bytes: &[u8], qualified: bool) -> bool {
    let mut state = 0;
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant i <= bytes.len(), state == id_prefix(bytes@, i as nat),
        decreases bytes.len() - i
    ))]
    while i < bytes.len() {
        state = id_step(state, bytes[i]);
        i += 1;
    }
    state == if qualified { 3 } else { 1 }
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires present ==> duplicate.requires(()), !present ==> decode.requires(()),
    ensures if present { out matches Err(e) && duplicate.ensures((), e) }
        else { decode.ensures((), out) }
))]
pub fn json_field<T, E>(
    present: bool,
    duplicate: impl FnOnce() -> E,
    decode: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    if present {
        return Err(duplicate());
    }
    decode()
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

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result.is_none() == (pending == 0),
        result matches Some((remaining, enqueue)) ==>
            remaining as int + 1 == pending && enqueue == (pending == 1)
))]
pub fn advance_queue(pending: usize) -> Option<(usize, bool)> {
    let remaining = consume_predecessor(pending)?;
    Some((remaining, remaining == 0))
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

/// Each pop consumes one of at most n queue positions. Every adjacency
/// scan consumes one of the entries of that finite row.
#[cfg_attr(verus_keep_ghost,verus_spec(result =>
    ensures
        result matches Ok((depth, parent)) ==> {
            &&& depth.len() == adj.len() && parent.len() == adj.len()
            &&& root < depth.len() && depth@[root as int] == 0
            &&& forall|i: int| 0 <= i < depth.len() && i != root && #[trigger] depth@[i] < depth.len() ==>
                parent@[i] < arcs.len() && arcs@[parent@[i] as int].1 == i
                && arcs@[parent@[i] as int].0 < depth.len()
                && depth@[arcs@[parent@[i] as int].0 as int] < depth@[i]
            &&& forall|i: int| 0 <= i < arcs.len() ==>
                (#[trigger] arcs@[i]).0 < depth.len() && arcs@[i].1 < depth.len()
                && (depth@[arcs@[i].0 as int] < depth.len() ==> depth@[arcs@[i].1 as int] < depth.len())
        },
        result matches Err(e) ==> e@ == "invalid adjacency index"@
            || e@ == "incomplete traversal or invalid predecessor"@
))]
pub fn reach(
    root: usize,
    adj: &[Vec<usize>],
    arcs: &[(usize, usize)],
) -> Result<(Vec<usize>, Vec<usize>), &'static str> {
    let n = adj.len();
    if root >= n {
        return Err("invalid adjacency index");
    }
    let mut depth = Vec::new();
    let mut parent = Vec::new();
    #[cfg_attr(verus_keep_ghost,verus_spec(
        invariant depth.len()<=n,depth.len()==parent.len(),
        decreases n-depth.len()
    ))]
    while depth.len() < n {
        depth.push(n);
        parent.push(arcs.len());
    }
    let mut queue = Vec::new();
    queue.push(root);
    depth[root] = 0;
    let mut head = 0;
    #[cfg_attr(verus_keep_ghost,verus_spec(
        invariant head<=queue.len(),queue.len()<=n,depth.len()==n,parent.len()==n,n==adj.len(),
        decreases n-head
    ))]
    while head < queue.len() {
        let at = queue[head];
        if at >= n || depth[at] >= n {
            return Err("invalid adjacency index");
        }
        let d = depth[at] + 1;
        let row = &adj[at];
        let mut k = 0;
        #[cfg_attr(verus_keep_ghost,verus_spec(
            invariant k<=row.len(),head<queue.len(),queue.len()<=n,depth.len()==n,parent.len()==n,
            decreases row.len()-k
        ))]
        while k < row.len() {
            let e = row[k];
            if e >= arcs.len() {
                return Err("invalid adjacency index");
            }
            let (from, to) = arcs[e];
            if from != at || to >= n {
                return Err("invalid adjacency index");
            }
            if depth[to] == n {
                if queue.len() >= n || d >= n {
                    return Err("invalid adjacency index");
                }
                depth[to] = d;
                parent[to] = e;
                queue.push(to);
            }
            k += 1;
        }
        head += 1;
    }
    if !parents_valid(root, arcs, &depth, &parent) || !closed_set(arcs, &depth) {
        return Err("incomplete traversal or invalid predecessor");
    }
    Ok((depth, parent))
}

/// Distances below n are reachable. Each non-root has a real incoming
/// arc from a smaller distance. Thus following predecessors terminates.
#[cfg_attr(verus_keep_ghost,verus_spec(ok =>
    ensures ok ==> root<depth.len() && depth@[root as int]==0 && parent_edge.len()==depth.len() &&
        (forall |i:int|0<=i<depth.len() && i!=root && #[trigger] depth@[i]<depth.len() ==>
        parent_edge@[i]<arcs.len() && arcs@[parent_edge@[i] as int].1==i && arcs@[parent_edge@[i] as int].0<depth.len() &&
        depth@[arcs@[parent_edge@[i] as int].0 as int]<depth@[i])
))]
pub fn parents_valid(
    root: usize,
    arcs: &[(usize, usize)],
    depth: &[usize],
    parent_edge: &[usize],
) -> bool {
    if root >= depth.len() || depth[root] != 0 || parent_edge.len() != depth.len() {
        return false;
    }
    let mut k = 0usize;
    #[cfg_attr(verus_keep_ghost,verus_spec(
        invariant k<=depth.len(),parent_edge.len()==depth.len(),
            forall |i:int|0<=i<k && i!=root && #[trigger] depth@[i]<depth.len() ==>
                parent_edge@[i]<arcs.len() && arcs@[parent_edge@[i] as int].1==i && arcs@[parent_edge@[i] as int].0<depth.len() &&
                depth@[arcs@[parent_edge@[i] as int].0 as int]<depth@[i],
        decreases depth.len()-k
    ))]
    while k < depth.len() {
        if k != root && depth[k] < depth.len() {
            if parent_edge[k] >= arcs.len() {
                return false;
            }
            let (parent, child) = arcs[parent_edge[k]];
            if child != k || parent >= depth.len() || depth[parent] >= depth[k] {
                return false;
            }
        }
        k += 1;
    }
    true
}

/// No arc can take a path from the reached set to an unmarked vertex.
#[cfg_attr(verus_keep_ghost,verus_spec(ok =>
    ensures ok ==> (forall |i:int|0<=i<arcs.len() ==>
        (#[trigger] arcs@[i]).0<depth.len() && arcs@[i].1<depth.len() &&
        (depth@[arcs@[i].0 as int]<depth.len() ==> depth@[arcs@[i].1 as int]<depth.len()))
))]
pub fn closed_set(arcs: &[(usize, usize)], depth: &[usize]) -> bool {
    let mut k = 0usize;
    #[cfg_attr(verus_keep_ghost,verus_spec(
        invariant k<=arcs.len(),
            forall |i:int|0<=i<k ==>
            (#[trigger] arcs@[i]).0<depth.len() && arcs@[i].1<depth.len() &&
            (depth@[arcs@[i].0 as int]<depth.len() ==> depth@[arcs@[i].1 as int]<depth.len()),
        decreases arcs.len()-k
    ))]
    while k < arcs.len() {
        let (a, b) = arcs[k];
        if a >= depth.len()
            || b >= depth.len()
            || (depth[a] < depth.len() && depth[b] >= depth.len())
        {
            return false;
        }
        k += 1;
    }
    true
}

#[cfg(verus_keep_ghost)]
verus! {
    pub open spec fn gaps<T>(path: Seq<T>, ready: Seq<bool>, n: nat) -> Seq<T>
        decreases n
    {
        if n == 0 { Seq::empty() }
        else {
            let prior = gaps(path, ready, (n-1) as nat);
            if ready[n-1] { prior } else { prior.push(path[n-1]) }
        }
    }
}

/// Preserve every missing occurrence in the order declared by the receiver.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires path.len() == ready.len(),
    ensures out@.map_values(|id: &T| *id) == gaps(path@, ready@, path.len() as nat)
))]
pub fn missing_premises<'a, T>(path: &'a [T], ready: &[bool]) -> Vec<&'a T> {
    let mut missing = Vec::new();
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant i <= path.len(), path.len() == ready.len(),
            missing@.map_values(|id: &T| *id) == gaps(path@, ready@, i as nat),
        decreases path.len() - i
    ))]
    while i < path.len() {
        if !ready[i] {
            missing.push(&path[i]);
        }
        i += 1;
    }
    missing
}

/// Each deduction is a nonempty conjunction, independent of other alternatives.
#[cfg_attr(verus_keep_ghost, verus_spec(ok =>
    ensures ok == (premises.len()>0 && forall|i:int| 0<=i<premises.len() ==> #[trigger] premises@[i])
))]
pub fn path_ready(premises: &[bool]) -> bool {
    if premises.is_empty() {
        return false;
    }
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost,verus_spec(
        invariant i<=premises.len(),premises.len()>0,
            forall|j:int|0<=j<i ==> #[trigger] premises@[j],
        decreases premises.len()-i
    ))]
    while i < premises.len() {
        if !premises[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The alternatives and their order are fixed throughout a withdrawal.
/// Changing any argument forces a fresh row rather than a cached verdict.
#[cfg_attr(verus_keep_ghost, verus_spec(same =>
    ensures same == (prior.len()==now.len() && forall|i:int| 0<=i<now.len() ==>
          #[trigger] prior@[i] == now@[i]),
        same ==> prior@ =~= now@,
        same ==> ((prior.len()>0 && forall|i:int| 0<=i<prior.len() ==> #[trigger] prior@[i])
               == (now.len()>0 && forall|i:int| 0<=i<now.len() ==> #[trigger] now@[i]))
))]
pub fn same_premises(prior: &[bool], now: &[bool]) -> bool {
    if prior.len() != now.len() {
        return false;
    }
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost,verus_spec(
        invariant prior.len()==now.len(), i<=prior.len(),
            forall|j:int|0<=j<i ==> #[trigger] prior@[j]==now@[j],
        decreases prior.len()-i
    ))]
    while i < prior.len() {
        if prior[i] != now[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (base && candidate && prediction_only)
))]
pub fn prediction_bound(base: bool, candidate: bool, prediction_only: bool) -> bool {
    prediction_only && base && candidate
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (response && run && request_base && request_head && evidence_base && evidence_head)
))]
pub fn report_bound(
    response: bool,
    run: bool,
    request_base: bool,
    request_head: bool,
    evidence_base: bool,
    evidence_head: bool,
) -> bool {
    response && run && request_base && request_head && evidence_base && evidence_head
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (base && candidate && (standalone || same_plan))
))]
pub fn plan_bound(base: bool, candidate: bool, standalone: bool, same_plan: bool) -> bool {
    base && candidate && (standalone || same_plan)
}

#[cfg_attr(verus_keep_ghost, verus_spec(valid =>
    ensures valid == (parts.len() >= 2 && parts@[0]@ == ".chrono-harness"@ &&
        forall|i:int| 1 <= i < parts.len() ==> (#[trigger] parts@[i])@ != ""@
            && parts@[i]@ != "."@ && parts@[i]@ != ".."@)
))]
pub fn plan_config(parts: &[&str]) -> bool {
    if parts.len() < 2 || parts[0] != ".chrono-harness" {
        return false;
    }
    let mut i = 1;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant 1 <= i <= parts.len(),
            forall|j:int| 1 <= j < i ==> (#[trigger] parts@[j])@ != ""@
                && parts@[j]@ != "."@ && parts@[j]@ != ".."@,
        decreases parts.len() - i
    ))]
    while i < parts.len() {
        let part = parts[i];
        if part == "" || part == "." || part == ".." {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_spec(valid =>
    ensures valid == (same_plan && same_name && !duplicate)
))]
pub fn plan_row(same_plan: bool, same_name: bool, duplicate: bool) -> bool {
    same_plan && same_name && !duplicate
}

#[cfg_attr(verus_keep_ghost, verus_spec(valid =>
    requires retired == removed ==> complete.requires(()),
    ensures retired != removed ==> !valid,
        retired == removed ==> complete.ensures((), valid)
))]
pub fn standalone_removals<F: FnOnce() -> bool>(
    retired: usize,
    removed: usize,
    complete: F,
) -> bool {
    retired == removed && complete()
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (selection && paths && retired)
))]
pub fn plan_agrees(selection: bool, paths: bool, retired: bool) -> bool {
    selection && paths && retired
}

#[cfg_attr(verus_keep_ghost, verus_spec(status =>
    ensures status@ == if differences == 0 && ready { "matched"@ } else { "blocked"@ }
))]
pub fn compared_plan(differences: usize, ready: bool) -> &'static str {
    if ready && differences == 0 {
        "matched"
    } else {
        "blocked"
    }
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

/// The prefix alone cannot show that every remaining operation has a reason.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures
        (out == Some("ready")) == (ordered == total && blocked == 0 && cycles == 0),
        (out == Some("blocked")) == (ordered + blocked == total && 0 < cycles <= blocked),
        out.is_some() ==> out == Some("ready") || out == Some("blocked")
))]
pub fn plan_state(total: usize, ordered: usize, blocked: usize, cycles: usize) -> Option<&'static str> {
    if ordered > total || blocked != total - ordered || cycles > blocked {
        return None;
    }
    if blocked == 0 {
        Some("ready")
    } else if cycles > 0 {
        Some("blocked")
    } else {
        None
    }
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
