//! Lossless UTM query parameter and `#fragment` merging matching `SPEC.md` Section 3.

use std::collections::{BTreeMap, HashSet};

use url::{Url, form_urlencoded};

/// Merges non-empty `utm_params` into `destination_url` while preserving existing
/// non-colliding query parameters, port, path, and `#fragment`.
///
/// - Keys with `None` or empty string `""` values are ignored.
/// - Colliding keys in `destination_url` are overwritten by `utm_params`.
/// - If no non-empty UTM values remain, `destination_url` is returned unchanged.
#[must_use]
pub fn merge_utm_params(
    destination_url: &str,
    utm_params: Option<&BTreeMap<String, Option<String>>>,
) -> String {
    let Some(params) = utm_params else {
        return destination_url.to_owned();
    };

    let filtered: BTreeMap<&str, &str> = params
        .iter()
        .filter_map(|(k, v)| match v.as_deref() {
            Some(val) if !val.is_empty() => Some((k.as_str(), val)),
            _ => None,
        })
        .collect();

    if filtered.is_empty() {
        return destination_url.to_owned();
    }

    if let Ok(mut parsed) = Url::parse(destination_url) {
        let existing: Vec<(String, String)> = parsed
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let encoded = encode_merged_query(&existing, &filtered);
        parsed.set_query(Some(&encoded));
        return parsed.into();
    }

    merge_relative_url(destination_url, &filtered)
}

fn encode_merged_query(existing: &[(String, String)], overrides: &BTreeMap<&str, &str>) -> String {
    let mut serializer = form_urlencoded::Serializer::new(String::new());
    let mut written = HashSet::new();

    for (key, value) in existing {
        if let Some(override_val) = overrides.get(key.as_str()) {
            if written.insert(key.clone()) {
                serializer.append_pair(key, override_val);
            }
        } else {
            serializer.append_pair(key, value);
        }
    }

    for (key, value) in overrides {
        if !written.contains(*key) {
            serializer.append_pair(key, value);
        }
    }

    serializer.finish()
}

fn merge_relative_url(url: &str, overrides: &BTreeMap<&str, &str>) -> String {
    let (without_fragment, fragment) = match url.split_once('#') {
        Some((before, frag)) => (before, Some(frag)),
        None => (url, None),
    };

    let (base, existing_query) = match without_fragment.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (without_fragment, None),
    };

    let existing: Vec<(String, String)> = existing_query
        .map(|q| {
            form_urlencoded::parse(q.as_bytes())
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect()
        })
        .unwrap_or_default();

    let encoded = encode_merged_query(&existing, overrides);

    match fragment {
        Some(frag) => format!("{base}?{encoded}#{frag}"),
        None => format!("{base}?{encoded}"),
    }
}
