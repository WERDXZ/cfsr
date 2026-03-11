use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const DEFAULT_INPUT_PATH: &str = "redirects.txt";
const DEFAULT_KEEP_PATH: &str = "keep.txt";
const DEFAULT_OUTPUT_PATH: &str = "public/_redirects";

type AppResult<T> = Result<T, String>;

#[derive(Clone, Debug)]
struct Config {
    input: PathBuf,
    keep: PathBuf,
    output: PathBuf,
}

#[derive(Clone, Debug)]
struct RedirectRule {
    from: String,
    to: String,
    status: u16,
}

#[derive(Clone, Debug)]
struct ManifestEntry {
    slug: Option<String>,
    to: String,
    status: u16,
}

enum Command {
    Init(Config),
    Build(Config),
    Shorten { config: Config, target: String },
    Help,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

fn run() -> AppResult<()> {
    match parse_command(env::args().skip(1).collect())? {
        Command::Init(config) => init_project(&config),
        Command::Build(config) => build_redirects(&config),
        Command::Shorten { config, target } => {
            let redirects = materialize_redirects(&config)?;
            if let Some(existing) = redirects
                .iter()
                .find(|rule| rule.to == target && is_generated_slug(&rule.from))
            {
                println!("{}", existing.from);
            } else {
                println!("{}", generated_slug(&target));
            }
            Ok(())
        }
        Command::Help => {
            print_help();
            Ok(())
        }
    }
}

fn parse_command(args: Vec<String>) -> AppResult<Command> {
    if args.is_empty() {
        return Ok(Command::Build(default_config()));
    }

    match args[0].as_str() {
        "init" => Ok(Command::Init(parse_config_flags(&args[1..])?)),
        "build" => Ok(Command::Build(parse_config_flags(&args[1..])?)),
        "shorten" => parse_shorten_command(&args[1..]),
        "help" | "--help" | "-h" => Ok(Command::Help),
        _ => Err(format!("unsupported command: {}", args[0])),
    }
}

fn parse_shorten_command(args: &[String]) -> AppResult<Command> {
    let mut target = None;
    let mut flags = Vec::new();

    for arg in args {
        if target.is_none() && !arg.starts_with("--") {
            target = Some(arg.clone());
        } else {
            flags.push(arg.clone());
        }
    }

    let target = target.ok_or_else(|| "shorten requires a target URL".to_string())?;
    if !looks_like_url(&target) {
        return Err("target must start with http:// or https://".to_string());
    }

    Ok(Command::Shorten {
        config: parse_config_flags(&flags)?,
        target,
    })
}

fn parse_config_flags(args: &[String]) -> AppResult<Config> {
    let mut config = default_config();
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            "--input" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "missing value after --input".to_string())?;
                config.input = PathBuf::from(value);
            }
            "--keep" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "missing value after --keep".to_string())?;
                config.keep = PathBuf::from(value);
            }
            "--output" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "missing value after --output".to_string())?;
                config.output = PathBuf::from(value);
            }
            other => return Err(format!("unsupported flag: {other}")),
        }
        index += 1;
    }

    Ok(config)
}

fn default_config() -> Config {
    Config {
        input: PathBuf::from(DEFAULT_INPUT_PATH),
        keep: PathBuf::from(DEFAULT_KEEP_PATH),
        output: PathBuf::from(DEFAULT_OUTPUT_PATH),
    }
}

fn print_help() {
    println!(
        "cfsr\n\nCommands:\n  cfsr init [--input redirects.txt] [--keep keep.txt] [--output public/_redirects]\n      scaffold a new redirect project in an empty directory\n\n  cfsr build [--input redirects.txt] [--keep keep.txt] [--output public/_redirects]\n      validate redirects and write the Cloudflare output file\n\n  cfsr shorten <target> [--input redirects.txt] [--keep keep.txt]\n      print the deterministic generated short slug for a target URL\n\nManifest format:\n  slug https://example.com/path\n  slug https://example.com/path 301\n  https://example.com/path\n"
    );
}

fn init_project(config: &Config) -> AppResult<()> {
    let current_dir =
        env::current_dir().map_err(|err| format!("failed to read current directory: {err}"))?;
    let mut entries = current_dir
        .read_dir()
        .map_err(|err| format!("failed to read {}: {err}", current_dir.display()))?;

    if entries.next().is_some() {
        return Err(format!(
            "cannot initialize in non-empty directory: {}",
            current_dir.display()
        ));
    }

    if let Some(parent) = config.output.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create {}: {err}", parent.display()))?;
    }

    fs::write(&config.input, "# slug url [status]\n")
        .map_err(|err| format!("failed to write {}: {err}", config.input.display()))?;
    fs::write(
        &config.keep,
        "# Reserved slugs that should never be re-used\n",
    )
    .map_err(|err| format!("failed to write {}: {err}", config.keep.display()))?;
    fs::write(
        &config.output,
        format!("# Generated from {}\n", config.input.display()),
    )
    .map_err(|err| format!("failed to write {}: {err}", config.output.display()))?;
    fs::write(
        "wrangler.toml",
        "name = \"redirect-shortener\"\ncompatibility_date = \"2026-03-10\"\n\n[assets]\ndirectory = \"./public\"\n",
    )
    .map_err(|err| format!("failed to write wrangler.toml: {err}"))?;

    println!("initialized redirect project in {}", current_dir.display());
    Ok(())
}

fn build_redirects(config: &Config) -> AppResult<()> {
    let redirects = materialize_redirects(config)?;
    let mut output = format!("# Generated from {}\n", config.input.display());

    for redirect in redirects {
        output.push_str(&format!(
            "{} {} {}\n",
            redirect.from, redirect.to, redirect.status
        ));
    }

    if let Some(parent) = config.output.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create output dir {}: {err}", parent.display()))?;
    }

    fs::write(&config.output, output)
        .map_err(|err| format!("failed to write {}: {err}", config.output.display()))?;
    println!("wrote {}", config.output.display());
    Ok(())
}

fn materialize_redirects(config: &Config) -> AppResult<Vec<RedirectRule>> {
    let entries = load_manifest(&config.input)?;
    let reserved = load_reserved(&config.keep)?;
    let mut redirects = Vec::new();
    let mut occupied: HashMap<String, String> = HashMap::new();

    for slug in reserved {
        occupied.insert(slug, String::from("<reserved>"));
    }

    for entry in entries {
        let from = match entry.slug {
            Some(slug) => {
                if let Some(existing) = occupied.get(&slug) {
                    return Err(format!(
                        "slug already used or reserved: {slug} ({existing})"
                    ));
                }
                occupied.insert(slug.clone(), entry.to.clone());
                slug
            }
            None => {
                let slug = generated_slug(&entry.to);
                match occupied.get(&slug) {
                    Some(existing) if existing == &entry.to => {
                        return Err(format!(
                            "duplicate generated entry for {}: remove the repeated URL-only line",
                            entry.to
                        ));
                    }
                    Some(existing) => {
                        return Err(format!(
                            "generated slug collision: {slug} for {} conflicts with {existing}; pick an explicit slug",
                            entry.to
                        ));
                    }
                    None => {
                        occupied.insert(slug.clone(), entry.to.clone());
                        slug
                    }
                }
            }
        };

        validate_status(entry.status, &from)?;
        redirects.push(RedirectRule {
            from,
            to: entry.to,
            status: entry.status,
        });
    }

    Ok(redirects)
}

fn load_manifest(path: &Path) -> AppResult<Vec<ManifestEntry>> {
    if !path.exists() {
        return Ok(Vec::new());
    }

    let raw = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;

    let mut entries = Vec::new();
    for (index, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        let entry = match parts.as_slice() {
            [url] if looks_like_url(url) => ManifestEntry {
                slug: None,
                to: (*url).to_string(),
                status: 302,
            },
            [slug, url] => ManifestEntry {
                slug: Some(normalize_slug(slug)?),
                to: parse_url(url, path, index + 1)?,
                status: 302,
            },
            [slug, url, status] => ManifestEntry {
                slug: Some(normalize_slug(slug)?),
                to: parse_url(url, path, index + 1)?,
                status: parse_status(status, path, index + 1)?,
            },
            _ => {
                return Err(format!(
                    "invalid manifest line at {}:{}",
                    path.display(),
                    index + 1
                ));
            }
        };

        validate_status(entry.status, entry.slug.as_deref().unwrap_or("<generated>"))?;
        entries.push(entry);
    }

    Ok(entries)
}

fn load_reserved(path: &Path) -> AppResult<HashSet<String>> {
    if !path.exists() {
        return Ok(HashSet::new());
    }

    let raw = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    let mut set = HashSet::new();

    for (index, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let slug = normalize_slug(trimmed)
            .map_err(|err| format!("{}:{}: {err}", path.display(), index + 1))?;

        if !set.insert(slug.clone()) {
            return Err(format!(
                "duplicate reserved slug in {}: {slug}",
                path.display()
            ));
        }
    }

    Ok(set)
}

fn parse_url(value: &str, path: &Path, line: usize) -> AppResult<String> {
    if looks_like_url(value) {
        Ok(value.to_string())
    } else {
        Err(format!(
            "{}:{}: target must start with http:// or https://",
            path.display(),
            line
        ))
    }
}

fn parse_status(value: &str, path: &Path, line: usize) -> AppResult<u16> {
    value
        .parse::<u16>()
        .map_err(|_| format!("{}:{}: invalid status code {value}", path.display(), line))
}

fn validate_status(status: u16, slug: &str) -> AppResult<()> {
    match status {
        301 | 302 | 307 | 308 => Ok(()),
        _ => Err(format!("unsupported status code for {slug}: {status}")),
    }
}

fn normalize_slug(value: &str) -> AppResult<String> {
    let trimmed = value.trim().trim_matches('/');
    if trimmed.is_empty() {
        return Err("slug cannot be empty".to_string());
    }
    if trimmed.contains(char::is_whitespace) {
        return Err(format!("slug cannot contain whitespace: {value}"));
    }
    let slug = format!("/{trimmed}");
    if is_generated_slug(&slug) {
        return Err(format!("slug cannot use generated pattern: {slug}"));
    }
    Ok(slug)
}

fn generated_slug(target: &str) -> String {
    let hash = short_hash(target);
    let (prefix, rest) = hash.split_at(1);
    format!("/{prefix}/{rest}")
}

fn short_hash(value: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in value.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }

    let reduced = hash % 60_466_176;
    let base36 = to_base36(reduced);
    format!("{:0>5}", base36)
}

fn is_generated_slug(slug: &str) -> bool {
    let mut parts = slug.trim_matches('/').split('/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(prefix), Some(rest), None) => {
            prefix.len() == 1
                && rest.len() == 4
                && prefix
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit())
                && rest
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit())
        }
        _ => false,
    }
}

fn to_base36(mut value: u64) -> String {
    if value == 0 {
        return "0".to_string();
    }

    let mut chars = Vec::new();
    while value > 0 {
        let digit = (value % 36) as u8;
        let ch = match digit {
            0..=9 => (b'0' + digit) as char,
            _ => (b'a' + (digit - 10)) as char,
        };
        chars.push(ch);
        value /= 36;
    }
    chars.iter().rev().collect()
}

fn looks_like_url(value: &str) -> bool {
    value.starts_with("https://") || value.starts_with("http://")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        env::temp_dir().join(format!("cfsr-{label}-{nanos}"))
    }

    fn write_project(manifest: &str, keep: &str) -> Config {
        let root = temp_path("project");
        fs::create_dir_all(root.join("public")).unwrap();
        let input = root.join("redirects.txt");
        let keep_path = root.join("keep.txt");
        let output = root.join("public").join("_redirects");

        fs::write(&input, manifest).unwrap();
        fs::write(&keep_path, keep).unwrap();

        Config {
            input,
            keep: keep_path,
            output,
        }
    }

    #[test]
    fn generated_slug_uses_split_five_char_hash() {
        let slug = generated_slug("https://example.com/some/long/url");
        assert_eq!(slug, "/c/5cld");
        assert!(is_generated_slug(&slug));
    }

    #[test]
    fn explicit_slug_cannot_match_generated_pattern() {
        let error = normalize_slug("c/1234").unwrap_err();
        assert!(error.contains("generated pattern"));
    }

    #[test]
    fn duplicate_url_only_entries_fail() {
        let config = write_project(
            "https://example.com/a\nhttps://example.com/a\n",
            "# Reserved slugs\n",
        );

        let error = materialize_redirects(&config).unwrap_err();
        assert!(error.contains("duplicate generated entry"));
    }

    #[test]
    fn explicit_generated_pattern_in_manifest_fails() {
        let config = write_project("c/1234 https://example.com/a\n", "# Reserved slugs\n");

        let error = materialize_redirects(&config).unwrap_err();
        assert!(error.contains("generated pattern"));
    }

    #[test]
    fn keep_file_rejects_generated_slug_pattern() {
        let generated = generated_slug("https://example.com/a");
        let config = write_project(
            "https://example.com/a\n",
            &format!("# Reserved slugs\n{}\n", generated.trim_start_matches('/')),
        );

        let error = materialize_redirects(&config).unwrap_err();
        assert!(error.contains("generated pattern"));
    }
}
