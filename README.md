# cfsr

Tiny Rust CLI for managing Cloudflare Workers `_redirects` from a plain text manifest.

Install locally while developing:

```bash
cargo install --path .
```

## Files

- `redirects.txt`: source of truth for redirects.
- `keep.txt`: slugs that should never be auto-generated again.
- `public/_redirects`: generated output for Cloudflare Pages static asset redirects.
- `wrangler.toml`: minimal Cloudflare assets config created by `init`.

## Usage

Scaffold a new project in an empty directory:

```bash
cfsr init
```

Build the redirect file:

```bash
cfsr build
```

Build from custom paths:

```bash
cfsr build --input redirects.txt --keep keep.txt --output public/_redirects
```

Compute the deterministic generated short slug for a URL:

```bash
cfsr shorten https://example.com/some/long/url
```

## Manifest format

```txt
# slug url [status]
gh https://github.com/werdxz
docs https://developers.cloudflare.com/workers/static-assets/redirects/ 301
https://example.com/some/long/url
```

- `slug url` uses an explicit short path.
- `slug url status` uses an explicit short path and status code.
- `url` auto-generates a stable short path during build.
- Generated slugs use the `/{x}/{xxxx}` shape, like `/3/802k`.
- Explicit slugs cannot use that generated pattern.
- Repeated URL-only lines are rejected; keep only one generated entry per URL.

Use `cfsr shorten <url>` when you want to preview the generated key before adding the line yourself.
