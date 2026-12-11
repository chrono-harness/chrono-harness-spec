#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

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
