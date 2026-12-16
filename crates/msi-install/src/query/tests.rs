use std::alloc::System;
use std::string::String;

use super::*;
use crate::tests::{Fake, install_fixture};

const PRODUCT: &str = "{4D696E77-696E-4500-8000-000000000001}";

fn info(m: &mut Fake, property: &str) -> Result<String, u32> {
    product_info(&System, m, PRODUCT, property).map(|t| String::from_utf8(t.to_vec()).unwrap())
}

#[test]
fn the_queries_read_the_registration() {
    let mut m = Fake::windows();
    assert_eq!(product_state(&System, &mut m, PRODUCT), INSTALLSTATE_UNKNOWN);
    assert_eq!(info(&mut m, "VersionString"), Err(ERROR_UNKNOWN_PRODUCT));
    install_fixture(&mut m);
    assert_eq!(product_state(&System, &mut m, PRODUCT), INSTALLSTATE_DEFAULT);
    assert_eq!(product_state(&System, &mut m, "bogus"), INSTALLSTATE_INVALIDARG);
    // The values run 49606840429 read, for this package.
    assert_eq!(info(&mut m, "VersionString").as_deref(), Ok("1.2.3"));
    assert_eq!(info(&mut m, "InstalledProductName").as_deref(), Ok("Minwine Fixture"));
    assert_eq!(info(&mut m, "Publisher").as_deref(), Ok("minwine"));
    assert_eq!(info(&mut m, "Language").as_deref(), Ok("1033"));
    assert_eq!(info(&mut m, "Version").as_deref(), Ok("16908291"));
    assert_eq!(info(&mut m, "AssignmentType").as_deref(), Ok("1"));
    assert_eq!(info(&mut m, "PackageCode").as_deref(), Ok("{4D696E77-696E-4500-8000-0000000000AA}"));
    assert_eq!(info(&mut m, "PackageName").as_deref(), Ok("install.msi"));
    assert_eq!(info(&mut m, "LastUsedSource").as_deref(), Ok("n;1;C:\\packages\\"));
    assert_eq!(info(&mut m, "ProductID").as_deref(), Ok(""));
    assert_eq!(info(&mut m, "InstanceType").as_deref(), Ok("0"));
    assert_eq!(info(&mut m, "NoSuchProperty"), Err(ERROR_UNKNOWN_PROPERTY));
    assert!(info(&mut m, "LocalPackage").unwrap().starts_with("C:\\Windows\\Installer\\"));
}

#[test]
fn enumerations_end_with_no_more_items() {
    let mut m = Fake::windows();
    assert_eq!(enum_products(&System, &mut m, 0), Err(ERROR_NO_MORE_ITEMS));
    install_fixture(&mut m);
    assert_eq!(enum_products(&System, &mut m, 0).map(|t| t.to_vec()), Ok(PRODUCT.as_bytes().to_vec()));
    assert_eq!(enum_products(&System, &mut m, 1), Err(ERROR_NO_MORE_ITEMS));
    let upgrade = "{4D696E77-696E-4500-8000-0000000000FF}";
    assert_eq!(enum_related(&System, &mut m, upgrade, 0).map(|t| t.to_vec()), Ok(PRODUCT.as_bytes().to_vec()));
    assert_eq!(enum_related(&System, &mut m, upgrade, 1), Err(ERROR_NO_MORE_ITEMS));
    assert_eq!(enum_related(&System, &mut m, "x", 0), Err(ERROR_INVALID_PARAMETER));
}
