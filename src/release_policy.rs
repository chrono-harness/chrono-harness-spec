#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (count == 1)
))]
pub fn unique_match(count: usize) -> bool {
    count == 1
}

pub enum Lookup<'a> {
    Release(&'a str),
    Versions(&'a str),
}

/// A tag selects one release. Without a tag the argument is a requirement ID.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires tag.is_none() ==> product.requires((argument,)),
    ensures match tag {
        Some(t) => out == (argument, Lookup::Release(t)),
        None => product.ensures((argument,), out.0) && out.1 == Lookup::Versions(argument),
    }
))]
pub fn lookup<'a>(
    argument: &'a str,
    tag: Option<&'a str>,
    product: impl FnOnce(&'a str) -> &'a str,
) -> (&'a str, Lookup<'a>) {
    match tag {
        Some(t) => (argument, Lookup::Release(t)),
        None => (product(argument), Lookup::Versions(argument)),
    }
}

/// A request may carry an endpoint object or a direct commit.
#[cfg_attr(verus_keep_ghost, verus_spec(selected =>
    ensures selected == match commit { Some(id) => id, None => candidate }
))]
pub fn request_commit<'a, T>(candidate: &'a T, commit: Option<&'a T>) -> &'a T {
    match commit {
        Some(id) => id,
        None => candidate,
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (exit && operation)
))]
pub fn bound_execution(exit: bool, operation: bool) -> bool {
    exit && operation
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (host && tool && entry)
))]
pub fn execution_identity(host: bool, tool: bool, entry: bool) -> bool {
    host && tool && entry
}

#[cfg_attr(verus_keep_ghost, verus_spec(reason =>
    ensures
        reason.is_none() == (host && request && received && executed && (!runner || version)),
        (!host || !request) ==> reason == Some("host revision"),
        (host && request && !received) ==> reason == Some("received asset digest"),
        (host && request && received && !executed) ==> reason == Some("executed binary digest"),
        (host && request && received && executed && runner && !version) ==> reason == Some("runner version")
))]
pub fn adoption_mismatch(
    host: bool,
    request: bool,
    received: bool,
    executed: bool,
    runner: bool,
    version: bool,
) -> Option<&'static str> {
    if !host || !request {
        Some("host revision")
    } else if !received {
        Some("received asset digest")
    } else if !executed {
        Some("executed binary digest")
    } else if runner && !version {
        Some("runner version")
    } else {
        None
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures (result@ == "adopted"@) == reason.is_none(),
        (result@ == "mismatch"@) == reason.is_some()
))]
pub fn adoption_state(reason: Option<&str>) -> &'static str {
    if reason.is_none() {
        "adopted"
    } else {
        "mismatch"
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures out@ == if reverse { path@.reverse() } else { path@ }
))]
pub fn adoption_path<T>(mut path: Vec<T>, reverse: bool) -> Vec<T> {
    if reverse {
        path.reverse();
    }
    path
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures (out == 1) == ready, (out == 2) == (!ready && planned), (out == 0) == (!ready && !planned)
))]
pub fn tag_destination(ready: bool, planned: bool) -> u8 {
    if ready {
        1
    } else if planned {
        2
    } else {
        0
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures (out == 1) == (historical && same), (out == 2) == (historical && !same), (out == 0) == !historical
))]
pub fn historical_source(historical: bool, same: bool) -> u8 {
    if !historical {
        0
    } else if same {
        1
    } else {
        2
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures (out == 2) == invalid, (out == 1) == (!invalid && (changed || planned || declared)),
            (out == 0) == (!invalid && !changed && !planned && !declared)
))]
pub fn version_destination(invalid: bool, changed: bool, planned: bool, declared: bool) -> u8 {
    if invalid {
        2
    } else if changed || planned || declared {
        1
    } else {
        0
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(ok =>
    ensures ok == (tag && url && published && !draft && preview && source)
))]
pub fn published_identity(
    tag: bool,
    url: bool,
    published: bool,
    draft: bool,
    preview: bool,
    source: bool,
) -> bool {
    tag && url && published && !draft && preview && source
}

/// SemVer uses a hyphen before an optional build suffix to start a preview.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures out == (dash.is_some() && (plus.is_none() || dash.unwrap() < plus.unwrap()))
))]
pub fn preview_positions(dash: Option<usize>, plus: Option<usize>) -> bool {
    match (dash, plus) {
        (Some(i), Some(j)) => i < j,
        (Some(_), None) => true,
        _ => false,
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures out == (preview && stable_target && !historical)
))]
pub fn inherited_declaration(preview: bool, stable_target: bool, historical: bool) -> bool {
    preview && stable_target && !historical
}

/// An exact preview declaration replaces the inherited row in its original slot.
#[cfg_attr(verus_keep_ghost, verus_spec(
    requires index <= old(rows).len(),
    ensures final(rows)@ == if index == old(rows).len() {
        old(rows)@.push(row)
    } else {
        old(rows)@.update(index as int, row)
    }
))]
pub fn record_declaration<T>(rows: &mut Vec<T>, index: usize, row: T) {
    if index == rows.len() {
        rows.push(row);
    } else {
        rows[index] = row;
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (!pinned || source@ == commit@)
))]
pub fn release_source(pinned: bool, source: &str, commit: &str) -> bool {
    !pinned || source == commit
}

#[cfg_attr(verus_keep_ghost, verus_spec(label =>
    ensures (label@ == "historical-records"@) == (count > 0),
        (label@ == "unknown"@) == (count == 0)
))]
pub fn historical_coverage(count: usize) -> &'static str {
    if count == 0 {
        "unknown"
    } else {
        "historical-records"
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures (out == 2) == public, (out == 1) == (!public && present),
            (out == 0) == (!public && !present)
))]
pub fn publication_case(present: bool, public: bool) -> u8 {
    if public {
        2
    } else if present {
        1
    } else {
        0
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(out => ensures out == (optional && not_found)))]
pub fn absent_release(optional: bool, not_found: bool) -> bool {
    optional && not_found
}

pub enum ListingError {
    MissingDraftFlag,
    Duplicate,
}

/// Check the listing schema even for non-SemVer rows. Only index a valid tag once.
#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires has_draft && semver ==> insert.requires(()),
    ensures match out {
        Err(ListingError::MissingDraftFlag) => !has_draft,
        Err(ListingError::Duplicate) => has_draft && semver && insert.ensures((), false),
        Ok(()) => has_draft && (!semver || insert.ensures((), true)),
    }
))]
pub fn list_release(
    has_draft: bool,
    semver: bool,
    insert: impl FnOnce() -> bool,
) -> Result<(), ListingError> {
    if !has_draft {
        return Err(ListingError::MissingDraftFlag);
    }
    if semver && !insert() {
        return Err(ListingError::Duplicate);
    }
    Ok(())
}

pub enum BlobError {
    Encoding,
    Contents,
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures match out {
        Ok(text) => base64 && content == Some(text),
        Err(BlobError::Encoding) => !base64,
        Err(BlobError::Contents) => base64 && content.is_none(),
    }
))]
pub fn blob_text(base64: bool, content: Option<&str>) -> Result<&str, BlobError> {
    if !base64 {
        return Err(BlobError::Encoding);
    }
    match content {
        Some(text) => Ok(text),
        None => Err(BlobError::Contents),
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    requires observed@ == expected@ ==> parse.requires(()),
    ensures match out {
        Some(result) => observed@ == expected@ && parse.ensures((), result),
        None => observed@ != expected@,
    }
))]
pub fn parse_blob<T>(observed: &str, expected: &str, parse: impl FnOnce() -> T) -> Option<T> {
    if observed == expected {
        Some(parse())
    } else {
        None
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures (out == 1) == commit, (out == 2) == (!commit && annotated && !seen),
            (out == 0) == (!commit && (!annotated || seen))
))]
pub fn tag_target(commit: bool, annotated: bool, seen: bool) -> u8 {
    if commit {
        1
    } else if annotated && !seen {
        2
    } else {
        0
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(out =>
    ensures out == (unique && kind_matches && (!blob || regular))
))]
pub fn tree_entry(unique: bool, kind_matches: bool, blob: bool, regular: bool) -> bool {
    unique && kind_matches && (!blob || regular)
}

#[cfg_attr(verus_keep_ghost, verus_spec(out => ensures out == (complete && has_text)))]
pub fn use_inline_blob(complete: bool, has_text: bool) -> bool {
    complete && has_text
}

/// Each distinct commit has at most one regular catalog, even when tags share it.
#[cfg_attr(verus_keep_ghost, verus_spec(gaps =>
    ensures gaps.is_some() == (catalogs <= commits),
        gaps.is_some() ==> gaps.unwrap() + catalogs == commits
))]
pub fn catalog_gaps(commits: usize, catalogs: usize) -> Option<usize> {
    commits.checked_sub(catalogs)
}

#[cfg_attr(verus_keep_ghost, verus_spec(accepted =>
    ensures accepted == (null || count == Some(0usize))
))]
pub fn query_errors_clear(null: bool, count: Option<usize>) -> bool {
    null || count == Some(0)
}

#[cfg_attr(verus_keep_ghost, verus_spec(accepted =>
    ensures accepted == (commit && valid)
))]
pub fn published_commit(commit: bool, valid: bool) -> bool {
    commit && valid
}

#[cfg_attr(verus_keep_ghost, verus_spec(accepted =>
    ensures accepted == (blob && observed@ == requested@)
))]
pub fn catalog_blob(blob: bool, observed: &str, requested: &str) -> bool {
    blob && observed == requested
}
