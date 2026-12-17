//! Facts about the Mac that the shell may want to adapt to.

use std::fs;

const PRODUCT_NAME: &str = "/sys/class/dmi/id/product_name";

/// Whether the keyboard lacks a physical Esc key, so the bar should offer one.
/// Unknown or unreadable models are assumed to have one.
pub fn needs_esc() -> bool {
    fs::read_to_string(PRODUCT_NAME).is_ok_and(|name| model_needs_esc(name.trim()))
}

/// The 2016-2019 MacBook Pros put Esc on the Touch Bar; the 16" (late 2019)
/// and every later model have a physical key. Of these, only the T2 models
/// (`MacBookPro15,*`) are supported, but the older ones answer the same.
fn model_needs_esc(product: &str) -> bool {
    ["MacBookPro13,", "MacBookPro14,", "MacBookPro15,"]
        .iter()
        .any(|prefix| product.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::model_needs_esc;

    #[test]
    fn esc_by_model() {
        for model in [
            "MacBookPro15,1",
            "MacBookPro15,2",
            "MacBookPro15,3",
            "MacBookPro15,4",
        ] {
            assert!(model_needs_esc(model), "{model}");
        }
        for model in [
            "MacBookPro16,1",
            "MacBookPro16,2",
            "MacBookPro16,3",
            "MacBookPro16,4",
            "",
            "Mac",
        ] {
            assert!(!model_needs_esc(model), "{model}");
        }
    }
}
