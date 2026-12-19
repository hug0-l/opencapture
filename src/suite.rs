//! Bundled OpenCapture suite descriptor.
//!
//! Decision (cleanroom-spec README, 2026-12-18): the original capture platform (`30-*`),
//! source service (`40-*`) and streaming service (`50-*`) are reimplemented as **one bundled
//! suite** in this repository — one installer/bundle, one shared persistence service,
//! one shared codec/media policy.  This module is the machine-readable bundle manifest
//! used by the installer, the CLI (`opencapture suite`) and tests.

pub const BUNDLE_NAME: &str = "OpenCapture Suite";
pub const BUNDLE_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Shared persistence role used by every product in the bundle (the originals install a
/// single "the original vendor Live Persistence Service" shared by source service and streaming service).
pub const PERSISTENCE_SERVICE: &str = "OpenCapture Persistence Service";
/// Own service-account convention; no vendor accounts.
pub const SERVICE_ACCOUNT_DEFAULT: &str = "NT AUTHORITY\\LocalSystem";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductBundle {
    /// stable id used by CLI/config (`capture`, `source`, `stream`).
    pub id: &'static str,
    /// own product name (no vendor marks).
    pub display_name: &'static str,
    /// cleanroom-spec document reference.
    pub spec_ref: &'static str,
    /// own Windows service name (empty for the persistence role).
    pub service_name: &'static str,
    /// own service executable / main binary name.
    pub exe_name: &'static str,
    /// install sub-directory under the shared bundle install root.
    pub install_dir: &'static str,
    /// specification requirement-ID prefix.
    pub requirement_prefix: &'static str,
    /// true when the product is part of the default bundle install.
    pub bundled: bool,
}

pub const PRODUCTS: [ProductBundle; 3] = [
    ProductBundle {
        id: "capture",
        display_name: "OpenCapture Capture",
        spec_ref: "cleanroom-spec/30-capture-4.0.1-spec.md",
        service_name: "OpenCapture Capture Service",
        exe_name: "occapture.exe",
        install_dir: "Capture Server",
        requirement_prefix: "LC-",
        bundled: true,
    },
    ProductBundle {
        id: "source",
        display_name: "OpenCapture Source",
        spec_ref: "cleanroom-spec/40-livesource-3.3.0-spec.md",
        service_name: "OpenCapture Source Service",
        exe_name: "ocsource.exe",
        install_dir: "Source Server",
        requirement_prefix: "LS-",
        bundled: true,
    },
    ProductBundle {
        id: "stream",
        display_name: "OpenCapture Stream",
        spec_ref: "cleanroom-spec/50-livestream-3.1.7-spec.md",
        service_name: "OpenCapture Stream Service",
        exe_name: "ocstream.exe",
        install_dir: "Stream Server",
        requirement_prefix: "LV-",
        bundled: true,
    },
];

pub fn product(id: &str) -> Option<&'static ProductBundle> {
    PRODUCTS.iter().find(|p| p.id == id)
}

/// List of services the bundle installer creates: the shared persistence service plus one
/// service per bundled product.
pub fn installed_services() -> Vec<&'static str> {
    let mut v = vec![PERSISTENCE_SERVICE];
    v.extend(PRODUCTS.iter().filter(|p| p.bundled).map(|p| p.service_name));
    v
}

/// Validate bundle invariants (unique ids / service names / install dirs / requirement prefixes).
pub fn validate() -> Result<(), String> {
    for (i, p) in PRODUCTS.iter().enumerate() {
        if p.id.is_empty() || p.service_name.is_empty() || p.install_dir.is_empty() || p.requirement_prefix.is_empty() {
            return Err(format!("product {i} has an empty required field"));
        }
        for q in &PRODUCTS[i + 1..] {
            if p.id == q.id { return Err(format!("duplicate product id {}", p.id)); }
            if p.service_name == q.service_name { return Err(format!("duplicate service name {}", p.service_name)); }
            if p.install_dir == q.install_dir { return Err(format!("duplicate install dir {}", p.install_dir)); }
            if p.requirement_prefix == q.requirement_prefix { return Err(format!("duplicate requirement prefix {}", p.requirement_prefix)); }
        }
        if p.service_name == PERSISTENCE_SERVICE {
            return Err(format!("product {} reuses the persistence service name", p.id));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_suite_manifest() {
        assert!(validate().is_ok());
        assert_eq!(PRODUCTS.len(), 3);
        assert!(product("capture").is_some() && product("source").is_some() && product("stream").is_some());
        assert!(product("vantage").is_none());
        let svcs = installed_services();
        assert_eq!(svcs.len(), 4);
        assert_eq!(svcs[0], PERSISTENCE_SERVICE);
        assert!(svcs.contains(&"OpenCapture Source Service"));
        assert!(svcs.contains(&"OpenCapture Stream Service"));
        assert!(svcs.contains(&"OpenCapture Capture Service"));
        // every bundled product must name its spec document and requirement prefix
        for p in &PRODUCTS {
            assert!(p.bundled);
            assert!(p.spec_ref.starts_with("cleanroom-spec/"));
            assert!(p.display_name.starts_with("OpenCapture "));
        }
    }
}
