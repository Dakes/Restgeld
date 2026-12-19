//! Links to the project's issue forms on GitHub (statement-import: Problem report; app-shell:
//! Problem report from the settings). The app sends nothing itself: the link opens in the
//! browser only when the user clicks it, with the fields filled in that the caller passes.

/// The issue form `template` (a file in `.github/ISSUE_TEMPLATE/`) with these fields filled in,
/// each named by the `id` of its form field.
pub fn form_url(template: &str, fields: &[(&str, &str)]) -> String {
    let mut url = format!("{}/issues/new?template={}", env!("CARGO_PKG_REPOSITORY"), encode(template));
    for (id, value) in fields {
        url.push('&');
        url.push_str(&encode(id));
        url.push('=');
        url.push_str(&encode(value));
    }
    url
}

/// The running build as the issue forms ask for it: `Restgeld 0.2.0 (linux x86_64)`.
pub fn build() -> String {
    let (version, os, arch) = (env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    format!("{} {version} ({os} {arch})", crate::app::APP_NAME)
}

/// Percent-encoding of a query value: unreserved characters stay, every other byte of the
/// UTF-8 text becomes `%XX`.
fn encode(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_url_encodes_its_fields() {
        assert_eq!(
            form_url("problem.yml", &[("version", "Restgeld 0.2.0 (linux x86_64)"), ("what", "a&b#ä\n")]),
            "https://github.com/Dakes/Restgeld/issues/new?template=problem.yml\
             &version=Restgeld%200.2.0%20%28linux%20x86_64%29&what=a%26b%23%C3%A4%0A"
        );
        assert_eq!(
            build(),
            format!("Restgeld {} ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH)
        );
    }
}
