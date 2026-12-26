//! A prompt and its on-disk representation: Markdown with optional TOML
//! frontmatter between `+++` lines.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompt {
    pub name: String,
    pub description: String,
    pub tags: Vec<String>,
    pub body: String,
}

/// Unknown keys are rejected because rewriting the file would drop them.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Frontmatter {
    description: String,
    tags: Vec<String>,
}

impl Prompt {
    pub fn parse(name: &str, document: &str) -> Result<Self> {
        let document = document.replace("\r\n", "\n");
        let (meta, body) = match document.strip_prefix("+++\n") {
            Some(rest) => rest
                .split_once("\n+++\n")
                .context("frontmatter is missing its closing +++")?,
            None => ("", document.as_str()),
        };
        let meta: Frontmatter = toml::from_str(meta).context("invalid frontmatter")?;
        Ok(Self {
            name: name.to_owned(),
            description: meta.description,
            tags: meta.tags,
            // Not trim(), which would eat the first line's indentation.
            body: body.trim_start_matches('\n').trim_end().to_owned(),
        })
    }

    pub fn to_document(&self) -> Result<String> {
        // A line break could put a `+++` line inside the frontmatter.
        let one_line = |s: &String| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let meta = toml::to_string(&Frontmatter {
            description: one_line(&self.description),
            tags: self.tags.iter().map(one_line).collect(),
        })?;
        Ok(format!("+++\n{meta}+++\n\n{}\n", self.body.trim_end()))
    }

    /// True when every word of `query` appears in the name, description or tags.
    pub fn matches(&self, query: &str) -> bool {
        let haystack =
            format!("{} {} {}", self.name, self.description, self.tags.join(" ")).to_lowercase();
        query
            .to_lowercase()
            .split_whitespace()
            .all(|word| haystack.contains(word))
    }
}

/// Names double as file names and shell arguments, so they stay lowercase
/// (macOS file systems ignore case) and free of separators and leading dashes.
pub fn validate_name(name: &str) -> Result<()> {
    let valid = !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '-' | '_'));
    if !valid {
        bail!("invalid prompt name {name:?}: use lowercase letters, digits, '-' and '_'");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_round_trip() {
        for body in ["    indented\n\n+++\nnot a fence", "+++\nx = 1\n+++"] {
            let original = Prompt {
                name: "review".into(),
                description: "Say \"hi\" then review".into(),
                tags: vec!["git".into(), "code".into()],
                body: body.into(),
            };
            let parsed = Prompt::parse("review", &original.to_document().unwrap()).unwrap();
            assert_eq!(parsed, original);
        }
    }

    #[test]
    fn fences_in_the_description_are_harmless() {
        let mut prompt = Prompt::parse("a", "body").unwrap();
        prompt.description = "one\n+++\ntwo".into();
        let parsed = Prompt::parse("a", &prompt.to_document().unwrap()).unwrap();
        assert_eq!(parsed.description, "one +++ two");
        assert_eq!(parsed.body, "body");
    }

    #[test]
    fn crlf_documents_parse() {
        let parsed = Prompt::parse("win", "+++\r\ntags = [\"a\"]\r\n+++\r\nx\r\ny\r\n").unwrap();
        assert_eq!(parsed.tags, ["a"]);
        assert_eq!(parsed.body, "x\ny");
    }

    #[test]
    fn plain_markdown_needs_no_frontmatter() {
        let parsed = Prompt::parse("plain", "\n# Title\n\ntext\n\n").unwrap();
        assert_eq!(parsed.body, "# Title\n\ntext");
        assert_eq!(parsed.description, "");
    }

    #[test]
    fn broken_frontmatter_is_an_error() {
        for document in ["+++\ntags = []\nbody", "+++\ntag = []\n+++\n"] {
            assert!(Prompt::parse("bad", document).is_err(), "{document:?}");
        }
    }

    #[test]
    fn names_are_safe_file_names() {
        for name in ["a", "code-review_2", "2fa"] {
            assert!(validate_name(name).is_ok(), "{name:?}");
        }
        for name in ["", "-x", "../x", "A", "a b"] {
            assert!(validate_name(name).is_err(), "{name:?}");
        }
    }
}
