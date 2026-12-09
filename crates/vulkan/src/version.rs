//! Version numbers reported at most as the registry's (D754 "Filtering").

use nt_types::vulkan::MAX_API_VERSION;

/// `apiVersion` as the guest sees it: the host's, clamped to 1.4.363.
pub const fn clamp(host: u32) -> u32 {
    if host > MAX_API_VERSION { MAX_API_VERSION } else { host }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nt_types::vulkan::make_api_version;

    #[test]
    fn clamps_to_the_registry() {
        assert_eq!(clamp(make_api_version(0, 1, 4, 400)), make_api_version(0, 1, 4, 363));
        assert_eq!(clamp(make_api_version(0, 1, 5, 0)), make_api_version(0, 1, 4, 363));
        assert_eq!(clamp(make_api_version(0, 1, 3, 280)), make_api_version(0, 1, 3, 280));
        assert_eq!(clamp(make_api_version(0, 1, 2, 198)), make_api_version(0, 1, 2, 198));
    }
}
