# Third-party notices

OpenCapture Core (`opencapture-core`) is licensed under the Apache License 2.0 (see `LICENSE`).
This file records the third-party Rust crates resolved in `Cargo.lock` for the current build and
test graph, with their exact version, SPDX license expression and the role they play in this
repository. The corresponding license texts are copied verbatim under `third_party/licenses/`.
All listed license expressions are permissive (MIT, Apache-2.0, ISC, BSD-3-Clause, Unlicense,
Unicode-3.0, CDLA-Permissive-2.0 and Apache-2.0 WITH LLVM-exception); no GPL, AGPL, LGPL, MPL, EPL,
SSPL or other copyleft license is used by these dependencies.

Notes:
- Versions and SPDX expressions come from `cargo metadata --format-version 1 --offline` for the
  resolved `Cargo.lock` graph (normal dependencies plus the `rcgen` test-only dev-dependency chain).
- `rcgen` and its transitive dependencies are only compiled into the test harness; they are not linked
  into the release `opencapture` binary.
- Each crate's license texts (e.g. `LICENSE`, `LICENSE-APACHE`, `LICENSE-MIT`, `COPYING`) are copied
  under `third_party/licenses/<crate>-<version>/`. Every crate ships license texts except
  `asn1-rs-impl` 0.2.0, which publishes no standalone file; its row notes that the MIT/Apache-2.0
  texts from the sibling `asn1-rs` crate of the same repository are included.
- If a crate offers a choice of licenses (e.g. `MIT OR Apache-2.0`), OpenCapture uses it under the
  terms of the Apache-2.0 license where available, consistent with the project license.

## Direct dependencies

| Crate | Version | License (SPDX) | Usage | License texts |
|---|---|---|---|---|
| `rcgen` | 0.14.12 | MIT OR Apache-2.0 | Test-only dependency: generates the ephemeral CA, server certificate and private key used by the loopback HTTPS tests (dev-dependency). | `third_party/licenses/rcgen-0.14.12/` (LICENSE) |
| `rustls` | 0.23.49 | Apache-2.0 OR ISC OR MIT | TLS implementation and certificate/hostname verification for outbound HTTPS and for the loopback TLS test server; configured with the `ring` provider (direct dependency). | `third_party/licenses/rustls-0.23.49/` (LICENSE-APACHE, LICENSE-ISC, LICENSE-MIT) |
| `rustls-pemfile` | 2.2.0 | Apache-2.0 OR ISC OR MIT | PEM certificate parsing for custom CA bundles (`OC_CAPTURE_TLS_CA_FILE`) (direct dependency). | `third_party/licenses/rustls-pemfile-2.2.0/` (LICENSE, LICENSE-APACHE, LICENSE-ISC, LICENSE-MIT) |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | JSON serialization/deserialization for the HTTP API, OpenAPI document, DIB reports and persisted engine state (direct dependency). | `third_party/licenses/serde_json-1.0.157/` (LICENSE-APACHE, LICENSE-MIT) |
| `ureq` | 2.12.1 | MIT OR Apache-2.0 | Outbound HTTP/HTTPS client for push uploads (`push_exec::http_put`), webhook delivery (`POST /api/webhooks/test`) and the background push daemon; built with default features disabled and the `tls` feature enabled (direct dependency). | `third_party/licenses/ureq-2.12.1/` (LICENSE-APACHE, LICENSE-MIT) |
| `webpki-roots` | 0.26.11 | CDLA-Permissive-2.0 | Public webpki root certificate trust anchors used for outbound HTTPS verification (direct dependency; webpki-roots 1.x is present in Cargo.lock as an additional resolved version). | `third_party/licenses/webpki-roots-0.26.11/` (LICENSE) |
| `webpki-roots` | 1.0.12 | CDLA-Permissive-2.0 | Public webpki root certificate trust anchors used for outbound HTTPS verification (direct dependency; webpki-roots 1.x is present in Cargo.lock as an additional resolved version). | `third_party/licenses/webpki-roots-1.0.12/` (LICENSE) |

## All resolved crates (Cargo.lock build + test graph)

| Crate | Version | License (SPDX) | Usage | License texts |
|---|---|---|---|---|
| `asn1-rs` | 0.7.2 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/asn1-rs-0.7.2/` (LICENSE-APACHE, LICENSE-MIT) |
| `asn1-rs-derive` | 0.6.0 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/asn1-rs-derive-0.6.0/` (LICENSE-APACHE, LICENSE-MIT) |
| `asn1-rs-impl` | 0.2.0 | MIT/Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/asn1-rs-impl-0.2.0/` (LICENSE-APACHE, LICENSE-MIT; same MIT/Apache-2.0 repository as asn1-rs) |
| `autocfg` | 1.5.2 | Apache-2.0 OR MIT | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/autocfg-1.5.2/` (LICENSE-APACHE, LICENSE-MIT) |
| `base64` | 0.22.1 | MIT OR Apache-2.0 | Base64 encoding/decoding used by ureq/rustls/rcgen dependency chains (transitive). | `third_party/licenses/base64-0.22.1/` (LICENSE-APACHE, LICENSE-MIT) |
| `base64` | 0.23.1 | MIT OR Apache-2.0 | Base64 encoding/decoding used by ureq/rustls/rcgen dependency chains (transitive). | `third_party/licenses/base64-0.23.1/` (LICENSE-APACHE, LICENSE-MIT) |
| `bit-vec` | 0.9.1 | Apache-2.0 OR MIT | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/bit-vec-0.9.1/` (LICENSE-APACHE, LICENSE-MIT) |
| `cc` | 1.15.0 | MIT OR Apache-2.0 | Build-time C compiler detection used by ring (transitive). | `third_party/licenses/cc-1.15.0/` (LICENSE-APACHE, LICENSE-MIT) |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 | Platform configuration macros (transitive). | `third_party/licenses/cfg-if-1.0.5/` (LICENSE-APACHE, LICENSE-MIT) |
| `data-encoding` | 2.11.1 | MIT | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/data-encoding-2.11.1/` (LICENSE) |
| `der-parser` | 10.0.0 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/der-parser-10.0.0/` (LICENSE-APACHE, LICENSE-MIT) |
| `deranged` | 0.5.9 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/deranged-0.5.9/` (LICENSE-Apache, LICENSE-MIT) |
| `displaydoc` | 0.2.7 | MIT OR Apache-2.0 | Transitive dependency required by rcgen, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/displaydoc-0.2.7/` (LICENSE-APACHE, LICENSE-MIT) |
| `find-msvc-tools` | 0.1.18 | MIT OR Apache-2.0 | Transitive dependency required by rcgen, rustls, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/find-msvc-tools-0.1.18/` (LICENSE-APACHE, LICENSE-MIT) |
| `form_urlencoded` | 1.2.3 | MIT OR Apache-2.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/form_urlencoded-1.2.3/` (LICENSE-APACHE, LICENSE-MIT) |
| `getrandom` | 0.2.17 | MIT OR Apache-2.0 | OS randomness for ring/rcgen key generation (transitive). | `third_party/licenses/getrandom-0.2.17/` (LICENSE-APACHE, LICENSE-MIT) |
| `icu_collections` | 2.4.0 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/icu_collections-2.4.0/` (LICENSE) |
| `icu_locale_core` | 2.4.0 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/icu_locale_core-2.4.0/` (LICENSE) |
| `icu_normalizer` | 2.4.0 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/icu_normalizer-2.4.0/` (LICENSE) |
| `icu_normalizer_data` | 2.4.0 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/icu_normalizer_data-2.4.0/` (LICENSE) |
| `icu_properties` | 2.4.0 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/icu_properties-2.4.0/` (LICENSE) |
| `icu_properties_data` | 2.4.0 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/icu_properties_data-2.4.0/` (LICENSE) |
| `icu_provider` | 2.4.0 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/icu_provider-2.4.0/` (LICENSE) |
| `idna` | 1.1.0 | MIT OR Apache-2.0 | Internationalized domain name handling used by url (transitive via ureq -> url). | `third_party/licenses/idna-1.1.0/` (LICENSE-APACHE, LICENSE-MIT) |
| `idna_adapter` | 1.2.2 | Apache-2.0 OR MIT | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/idna_adapter-1.2.2/` (LICENSE-APACHE, LICENSE-MIT) |
| `itoa` | 1.0.19 | MIT OR Apache-2.0 | Fast integer formatting for serde_json (transitive via serde_json). | `third_party/licenses/itoa-1.0.19/` (LICENSE-APACHE, LICENSE-MIT) |
| `lazy_static` | 1.5.1 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/lazy_static-1.5.1/` (LICENSE-APACHE, LICENSE-MIT) |
| `libc` | 0.2.191 | MIT OR Apache-2.0 | Operating-system bindings for ring/rcgen dependencies (transitive). | `third_party/licenses/libc-0.2.191/` (LICENSE-APACHE, LICENSE-MIT) |
| `litemap` | 0.8.3 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/litemap-0.8.3/` (LICENSE) |
| `log` | 0.4.35 | MIT OR Apache-2.0 | Logging facade used by rustls (transitive). | `third_party/licenses/log-0.4.35/` (LICENSE-APACHE, LICENSE-MIT) |
| `memchr` | 2.8.4 | Unlicense OR MIT | Byte search used by serde_json parsing (transitive via serde_json). | `third_party/licenses/memchr-2.8.4/` (COPYING, LICENSE-MIT, UNLICENSE) |
| `minimal-lexical` | 0.2.1 | MIT/Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/minimal-lexical-0.2.1/` (LICENSE-APACHE, LICENSE-MIT, LICENSE.md) |
| `nom` | 7.1.3 | MIT | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/nom-7.1.3/` (LICENSE) |
| `num-bigint` | 0.4.8 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/num-bigint-0.4.8/` (LICENSE-APACHE, LICENSE-MIT) |
| `num-conv` | 0.2.2 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/num-conv-0.2.2/` (LICENSE-Apache, LICENSE-MIT) |
| `num-integer` | 0.1.47 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/num-integer-0.1.47/` (LICENSE-APACHE, LICENSE-MIT) |
| `num-traits` | 0.2.19 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/num-traits-0.2.19/` (LICENSE-APACHE, LICENSE-MIT) |
| `oid-registry` | 0.8.1 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/oid-registry-0.8.1/` (LICENSE-APACHE, LICENSE-MIT) |
| `once_cell` | 1.21.4 | MIT OR Apache-2.0 | One-time initialization used by dependencies such as ring/rustls (transitive). | `third_party/licenses/once_cell-1.21.4/` (LICENSE-APACHE, LICENSE-MIT) |
| `pem` | 4.0.1 | MIT | PEM encoding used by rcgen for the test CA PEM file (transitive via rcgen, dev-dependency chain). | `third_party/licenses/pem-4.0.1/` (LICENSE.md) |
| `percent-encoding` | 2.3.2 | MIT OR Apache-2.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/percent-encoding-2.3.2/` (LICENSE-APACHE, LICENSE-MIT) |
| `potential_utf` | 0.1.6 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/potential_utf-0.1.6/` (LICENSE) |
| `powerfmt` | 0.2.1 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/powerfmt-0.2.1/` (LICENSE-Apache, LICENSE-MIT) |
| `proc-macro2` | 1.0.107 | MIT OR Apache-2.0 | Procedural-macro support used by derive macros (transitive via serde_derive/rcgen). | `third_party/licenses/proc-macro2-1.0.107/` (LICENSE-APACHE, LICENSE-MIT) |
| `quote` | 1.0.47 | MIT OR Apache-2.0 | Procedural-macro token quoting used by derive macros (transitive via serde_derive/rcgen). | `third_party/licenses/quote-1.0.47/` (LICENSE-APACHE, LICENSE-MIT) |
| `rcgen` | 0.14.12 | MIT OR Apache-2.0 | Test-only dependency: generates the ephemeral CA, server certificate and private key used by the loopback HTTPS tests (dev-dependency). | `third_party/licenses/rcgen-0.14.12/` (LICENSE) |
| `ring` | 0.17.14 | Apache-2.0 AND ISC | Cryptographic primitives and rustls `ring` provider (transitive via rustls/rcgen). | `third_party/licenses/ring-0.17.14/` (LICENSE, LICENSE-BoringSSL, LICENSE-other-bits) |
| `rusticata-macros` | 4.1.0 | MIT/Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/rusticata-macros-4.1.0/` (LICENSE-APACHE, LICENSE-MIT) |
| `rustls` | 0.23.49 | Apache-2.0 OR ISC OR MIT | TLS implementation and certificate/hostname verification for outbound HTTPS and for the loopback TLS test server; configured with the `ring` provider (direct dependency). | `third_party/licenses/rustls-0.23.49/` (LICENSE-APACHE, LICENSE-ISC, LICENSE-MIT) |
| `rustls-pemfile` | 2.2.0 | Apache-2.0 OR ISC OR MIT | PEM certificate parsing for custom CA bundles (`OC_CAPTURE_TLS_CA_FILE`) (direct dependency). | `third_party/licenses/rustls-pemfile-2.2.0/` (LICENSE, LICENSE-APACHE, LICENSE-ISC, LICENSE-MIT) |
| `rustls-pki-types` | 1.16.0 | MIT OR Apache-2.0 | Shared TLS certificate/key/trust-anchor types used by rustls, rustls-pemfile and rustls-webpki (transitive via rustls). | `third_party/licenses/rustls-pki-types-1.16.0/` (LICENSE-APACHE, LICENSE-MIT) |
| `rustls-webpki` | 0.103.17 | ISC | WebPKI certificate path validation used by rustls for outbound HTTPS verification (transitive via rustls). | `third_party/licenses/rustls-webpki-0.103.17/` (LICENSE) |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | Serialization traits used by serde_json and serde_derive (transitive via serde_json/rcgen). | `third_party/licenses/serde-1.0.230/` (LICENSE-APACHE, LICENSE-MIT) |
| `serde_core` | 1.0.230 | MIT OR Apache-2.0 | Core serde serialization/deserialization traits (transitive via serde_json/serde). | `third_party/licenses/serde_core-1.0.230/` (LICENSE-APACHE, LICENSE-MIT) |
| `serde_derive` | 1.0.230 | MIT OR Apache-2.0 | Derive macros for serde (transitive via serde/rcgen). | `third_party/licenses/serde_derive-1.0.230/` (LICENSE-APACHE, LICENSE-MIT) |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | JSON serialization/deserialization for the HTTP API, OpenAPI document, DIB reports and persisted engine state (direct dependency). | `third_party/licenses/serde_json-1.0.157/` (LICENSE-APACHE, LICENSE-MIT) |
| `shlex` | 2.0.1 | MIT OR Apache-2.0 | Transitive dependency required by rcgen, rustls, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/shlex-2.0.1/` (LICENSE-APACHE, LICENSE-MIT) |
| `smallvec` | 1.16.7 | MIT OR Apache-2.0 | Small-vector optimization used by dependencies such as rustls/rcgen (transitive). | `third_party/licenses/smallvec-1.16.7/` (LICENSE-APACHE, LICENSE-MIT) |
| `stable_deref_trait` | 1.2.1 | MIT OR Apache-2.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/stable_deref_trait-1.2.1/` (LICENSE-APACHE, LICENSE-MIT) |
| `subtle` | 2.6.1 | BSD-3-Clause | Constant-time primitives used by ring/rustls cryptographic checks (transitive). | `third_party/licenses/subtle-2.6.1/` (LICENSE) |
| `syn` | 2.0.119 | MIT OR Apache-2.0 | Rust syntax parsing used by derive macros and rcgen (transitive via serde_derive/rcgen). | `third_party/licenses/syn-2.0.119/` (LICENSE-APACHE, LICENSE-MIT) |
| `syn` | 3.0.10 | MIT OR Apache-2.0 | Rust syntax parsing used by derive macros and rcgen (transitive via serde_derive/rcgen). | `third_party/licenses/syn-3.0.10/` (LICENSE-APACHE, LICENSE-MIT) |
| `synstructure` | 0.13.2 | MIT | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/synstructure-0.13.2/` (LICENSE) |
| `synstructure` | 0.14.0 | MIT | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/synstructure-0.14.0/` (LICENSE) |
| `thiserror` | 2.0.21 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/thiserror-2.0.21/` (LICENSE-APACHE, LICENSE-MIT) |
| `thiserror-impl` | 2.0.21 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/thiserror-impl-2.0.21/` (LICENSE-APACHE, LICENSE-MIT) |
| `time` | 0.3.55 | MIT OR Apache-2.0 | Date/time types used by rcgen for certificate validity periods (transitive via rcgen, dev-dependency chain). | `third_party/licenses/time-0.3.55/` (LICENSE-Apache, LICENSE-MIT) |
| `time-core` | 0.1.9 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/time-core-0.1.9/` (LICENSE-Apache, LICENSE-MIT) |
| `time-macros` | 0.2.32 | MIT OR Apache-2.0 | Transitive dependency required by rcgen (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/time-macros-0.2.32/` (LICENSE-Apache, LICENSE-MIT) |
| `tinystr` | 0.8.5 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/tinystr-0.8.5/` (LICENSE) |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | Unicode identifier parsing used by proc-macro crates (transitive via proc-macro2/syn). | `third_party/licenses/unicode-ident-1.0.27/` (LICENSE-APACHE, LICENSE-MIT, LICENSE-UNICODE) |
| `untrusted` | 0.9.0 | ISC | Unsafe-code isolation helpers used by ring/rustls-webpki (transitive). | `third_party/licenses/untrusted-0.9.0/` (LICENSE.txt) |
| `ureq` | 2.12.1 | MIT OR Apache-2.0 | Outbound HTTP/HTTPS client for push uploads (`push_exec::http_put`), webhook delivery (`POST /api/webhooks/test`) and the background push daemon; built with default features disabled and the `tls` feature enabled (direct dependency). | `third_party/licenses/ureq-2.12.1/` (LICENSE-APACHE, LICENSE-MIT) |
| `url` | 2.5.9 | MIT OR Apache-2.0 | URL parsing used internally by ureq for HTTP/HTTPS requests (transitive via ureq). | `third_party/licenses/url-2.5.9/` (LICENSE-APACHE, LICENSE-MIT) |
| `utf8_iter` | 1.1.0 | Apache-2.0 OR MIT | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/utf8_iter-1.1.0/` (LICENSE-APACHE, LICENSE-MIT) |
| `utf_types` | 1.0.0 | Apache-2.0 OR MIT | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/utf_types-1.0.0/` (LICENSE-APACHE, LICENSE-MIT) |
| `wasi` | 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Transitive dependency required by rcgen, rustls, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/wasi-0.11.1+wasi-snapshot-preview1/` (LICENSE-APACHE, LICENSE-Apache-2.0_WITH_LLVM-exception, LICENSE-MIT) |
| `webpki-roots` | 0.26.11 | CDLA-Permissive-2.0 | Public webpki root certificate trust anchors used for outbound HTTPS verification (direct dependency; webpki-roots 1.x is present in Cargo.lock as an additional resolved version). | `third_party/licenses/webpki-roots-0.26.11/` (LICENSE) |
| `webpki-roots` | 1.0.12 | CDLA-Permissive-2.0 | Public webpki root certificate trust anchors used for outbound HTTPS verification (direct dependency; webpki-roots 1.x is present in Cargo.lock as an additional resolved version). | `third_party/licenses/webpki-roots-1.0.12/` (LICENSE) |
| `windows-sys` | 0.52.0 | MIT OR Apache-2.0 | Transitive dependency required by rcgen, rustls, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/windows-sys-0.52.0/` (license-apache-2.0, license-mit) |
| `windows-targets` | 0.52.6 | MIT OR Apache-2.0 | Transitive dependency required by rcgen, rustls, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/windows-targets-0.52.6/` (license-apache-2.0, license-mit) |
| `windows_aarch64_gnullvm` | 0.52.6 | MIT OR Apache-2.0 | Transitive dependency required by rcgen, rustls, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/windows_aarch64_gnullvm-0.52.6/` (license-apache-2.0, license-mit) |
| `windows_aarch64_msvc` | 0.52.6 | MIT OR Apache-2.0 | Transitive dependency required by rcgen, rustls, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/windows_aarch64_msvc-0.52.6/` (license-apache-2.0, license-mit) |
| `windows_i686_gnu` | 0.52.6 | MIT OR Apache-2.0 | Transitive dependency required by rcgen, rustls, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/windows_i686_gnu-0.52.6/` (license-apache-2.0, license-mit) |
| `windows_i686_gnullvm` | 0.52.6 | MIT OR Apache-2.0 | Transitive dependency required by rcgen, rustls, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/windows_i686_gnullvm-0.52.6/` (license-apache-2.0, license-mit) |
| `windows_i686_msvc` | 0.52.6 | MIT OR Apache-2.0 | Transitive dependency required by rcgen, rustls, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/windows_i686_msvc-0.52.6/` (license-apache-2.0, license-mit) |
| `windows_x86_64_gnu` | 0.52.6 | MIT OR Apache-2.0 | Transitive dependency required by rcgen, rustls, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/windows_x86_64_gnu-0.52.6/` (license-apache-2.0, license-mit) |
| `windows_x86_64_gnullvm` | 0.52.6 | MIT OR Apache-2.0 | Transitive dependency required by rcgen, rustls, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/windows_x86_64_gnullvm-0.52.6/` (license-apache-2.0, license-mit) |
| `windows_x86_64_msvc` | 0.52.6 | MIT OR Apache-2.0 | Transitive dependency required by rcgen, rustls, ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/windows_x86_64_msvc-0.52.6/` (license-apache-2.0, license-mit) |
| `writeable` | 0.6.4 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/writeable-0.6.4/` (LICENSE) |
| `x509-parser` | 0.18.1 | MIT OR Apache-2.0 | X.509 certificate parsing used by rcgen (transitive via rcgen, dev-dependency chain). | `third_party/licenses/x509-parser-0.18.1/` (LICENSE-APACHE, LICENSE-MIT) |
| `yasna` | 0.6.0 | MIT OR Apache-2.0 | ASN.1 encoding/decoding used by rcgen (transitive via rcgen, dev-dependency chain). | `third_party/licenses/yasna-0.6.0/` (LICENSE-APACHE, LICENSE-MIT) |
| `yoke` | 0.8.4 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/yoke-0.8.4/` (LICENSE) |
| `yoke-derive` | 0.8.4 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/yoke-derive-0.8.4/` (LICENSE) |
| `zerofrom` | 0.1.8 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/zerofrom-0.1.8/` (LICENSE) |
| `zerofrom-derive` | 0.1.8 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/zerofrom-derive-0.1.8/` (LICENSE) |
| `zeroize` | 1.9.2 | Apache-2.0 OR MIT | Secure memory wiping used by ring/rustls cryptographic material (transitive). | `third_party/licenses/zeroize-1.9.2/` (LICENSE-APACHE, LICENSE-MIT) |
| `zerotrie` | 0.2.5 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/zerotrie-0.2.5/` (LICENSE) |
| `zerovec` | 0.11.9 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/zerovec-0.11.9/` (LICENSE) |
| `zerovec-derive` | 0.11.7 | Unicode-3.0 | Transitive dependency required by ureq (resolved via Cargo.lock for the OpenCapture build/tests). | `third_party/licenses/zerovec-derive-0.11.7/` (LICENSE) |
| `zmij` | 1.0.23 | MIT | Floating-point formatting used by serde_json (transitive via serde_json). | `third_party/licenses/zmij-1.0.23/` (LICENSE-MIT) |

## License expression summary

| SPDX expression | Number of crates |
|---|---|
| (MIT OR Apache-2.0) AND Unicode-3.0 | 1 |
| Apache-2.0 AND ISC | 1 |
| Apache-2.0 OR ISC OR MIT | 2 |
| Apache-2.0 OR MIT | 6 |
| Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | 1 |
| BSD-3-Clause | 1 |
| CDLA-Permissive-2.0 | 2 |
| ISC | 2 |
| MIT | 6 |
| MIT OR Apache-2.0 | 57 |
| MIT/Apache-2.0 | 3 |
| Unicode-3.0 | 18 |
| Unlicense OR MIT | 1 |

Total resolved third-party crates documented: 101.

The license texts copied into `third_party/licenses/` are the authoritative texts shipped by the
respective crates. This notice file is informational and does not modify the terms of those licenses.
